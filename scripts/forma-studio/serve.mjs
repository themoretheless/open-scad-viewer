// node scripts/forma-studio/serve.mjs [port] — use the adjacent Forma checkout.
import { execFile } from 'node:child_process'
import fs from 'node:fs'
import { createHash, randomUUID } from 'node:crypto'
import { fileURLToPath } from 'node:url'
import { startWebPreview } from './web-preview.mjs'
import { disk } from './disk.mjs'
import { createServer } from '../../../forma/node_modules/vite/dist/node/index.js'

const root = fileURLToPath(new URL('../../../forma/', import.meta.url))
const project = disk(fs.realpathSync(fileURLToPath(new URL('../../forma-studio/', import.meta.url))))
const port = Number(process.argv[2] ?? 5194)
const host = '127.0.0.1'
const origin = 'http://' + host + ':' + port
const token = randomUUID()
const read = name => fs.readFileSync(new URL(name, import.meta.url), 'utf8')
function replace(source, match, value) {
  if (!source.includes(match)) throw Error('Изменилась версия Forma: ' + match)
  return source.replace(match, () => value)
}
const binary = fileURLToPath(new URL('../../forma-studio/target/debug/openscad-forma-studio', import.meta.url))
function renderWindow(command = 'studio-preview', scene = 'default') {
  const inputs = Object.fromEntries(
    Object.entries(project.snapshot())
      .filter(([p]) => p.startsWith('project/') && /\.(ui|json)$/.test(p))
      .map(([p, v]) => [p.endsWith('.ui') ? p.split('/').at(-1) : p, v]),
  )
  return new Promise((resolve, reject) => {
    const child = execFile(
      binary,
      [command, scene],
      { encoding: 'buffer', maxBuffer: 10000000, timeout: 30000 },
      (err, data, stderr) => {
        if (err) reject(Error(stderr.toString().slice(-600) || err.message))
        else resolve(data)
      },
    )
    child.stdin.on('error', reject)
    child.stdin.end(JSON.stringify(inputs))
  })
}
let catalog
function loadCatalog() {
  return (catalog ??= renderWindow('studio-states')
    .then(data => JSON.parse(data))
    .catch(error => {
      console.error('Studio preview:', error.message)
      catalog = undefined
      return {}
    }))
}
const plugin = {
  name: 'solid-workspace',
  enforce: 'pre',
  configureServer(server) {
    const stop = project.watch(
      () => {
        catalog = undefined
        server.ws.send('solid:changed', {})
      },
      error => {
        server.config.logger.error(error.message)
        server.ws.send('solid:watch-error', {})
      },
    )
    server.httpServer.once('close', stop)
    server.middlewares.use('/__solid_files', async (req, res) => {
      res.setHeader('Content-Type', 'application/json')
      res.setHeader('Cache-Control', 'no-store')
      if (
        req.method !== 'POST' ||
        req.headers.host !== origin.slice(7) ||
        req.headers.origin !== origin ||
        req.headers['x-forma-session'] !== token
      ) {
        res.writeHead(403)
        res.end('{}')
        return
      }
      try {
        let body = ''
        req.setEncoding('utf8')
        for await (const chunk of req) {
          body += chunk
          if (body.length > 8000000) throw Error('Слишком большой запрос')
        }
        const { edits, revision, render, states, scene } = JSON.parse(body)
        if (states) {
          res.end(JSON.stringify(await loadCatalog()))
          return
        }
        if (render) {
          if (scene && !/^[a-zA-Z-]+$/.test(scene)) throw Error('Unknown scene')
          const image = await renderWindow('studio-preview', scene)
          res.setHeader('Content-Type', 'image/png')
          res.end(image)
          return
        }
        if (edits?.length) catalog = undefined
        for (const edit of edits ?? []) project.save(edit)
        invalidateTemplates()
        const files = project.snapshot()
        const hash = createHash('sha256').update(JSON.stringify(files)).digest('hex')
        res.end(JSON.stringify(!edits ? files : { revision: hash, files: revision === hash ? undefined : files }))
      } catch (error) {
        res.writeHead(409)
        res.end(JSON.stringify({ error: error.message }))
      }
    })
  },
  resolveId(id) {
    if (id === 'virtual:solid' || id === 'virtual:solid-preview') return '\0' + id
  },
  load(id) {
    if (id === '\0virtual:solid-preview') return read('preview.mjs')
    if (id === '\0virtual:solid')
      return (read('window.mjs') + '\n' + read('client.mjs'))
        .replaceAll('SESSION_TOKEN', JSON.stringify(token))
        .replaceAll('WEB_PREVIEW_URL', JSON.stringify(web.resolvedUrls.local[0]))
  },
  transform(code, id) {
    if (id.endsWith('/src/tree/control-tree.js'))
      return replace(code, '#${n.props.key}', '#${n.props.key.expr ?? n.props.key}')
    if (id.endsWith('/src/preview/vector-preview.js'))
      return replace(code, 'host.append(backendBadge);', 'backendBadge.hidden = true;')
    if (id.endsWith('/src/canvas/canvas-tools.js')) return replace(code, 'Math.min(\n      2,', 'Math.min(\n      1,')
    if (id.endsWith('/src/app/state.js')) {
      // Keep the browser copy for recovery, but always load fresh source from disk.
      code = replace(
        code,
        "storageKey('forma-project')",
        "storageKey(isStudioControls ? 'forma-project' : 'forma-project:solid-disk')",
      )
      code = replace(
        code,
        'restoreProject(rawStoredProject, initialProject)',
        'isStudioControls ? restoreProject(rawStoredProject, initialProject) : initialProject',
      )
      return code
        .replace("storedRenderer === 'vector'", "storedRenderer !== 'html'")
        .replaceAll('knowledge-workspace', 'open-scad-viewer')
        .replace('Библиотека знаний · пример проекта', 'OpenSCAD · Solid')
    }
    if (id.endsWith('/src/compiler/components.js')) {
      return (
        "import {controlsLibrary as rawControls} from '../workspace/controls-library.js';import {materializeTheme} from '../../crates/forma/controls/tokens.js';const controlsLibrary=materializeTheme(rawControls,'dark');\n" +
        "import {previewFiles,previewState} from 'virtual:solid-preview';" +
        '\n' +
        replace(
          code,
          'const metricsContext = metrics;',
          'if(entry.startsWith("project/")) files = previewFiles({...controlsLibrary,...files},entry); const metricsContext = metrics;',
        )
      )
    }
    if (id.endsWith('/src/preview/preview-service.js')) {
      code = replace(code, 'splitPath,\n          {},', 'splitPath,\n          previewState(appState.files,splitPath),')
      code = code.replaceAll(
        "!appState.files['components/Button.ui']",
        "!appState.files['components/Button.ui'] && !appState.entry?.startsWith('project/')",
      )
      return (
        "import {previewFiles,previewState} from 'virtual:solid-preview';" +
        '\n' +
        replace(code, '...defState,', '...previewState(appState.files, appState.entry), ...defState,')
      )
    }
    if (id.endsWith('/src/workspace/workspace-service.js')) {
      return replace(
        code,
        "appState.storageKey('forma-project')",
        "appState.storageKey(appState.isStudioControls ? 'forma-project' : 'forma-project:solid-disk')",
      )
    }
    if (id.endsWith('/src/main.js')) {
      code = replace(
        code,
        'isGuide ? studioControlsProject : sampleProject',
        'isGuide ? studioControlsProject : initial',
      )
      code = replace(
        code,
        'const workspace = createWorkspaceService',
        `
        const initialOpen = coordinator.open
        const saveSolid = appState.isStudioControls ? null :
          connect(appState, coordinator, () => preview.compile(true), saveStatus)
        const workspace = createWorkspaceService`,
      )
      code = replace(code, 'coordinator.open(appState.active);', 'initialOpen(appState.active);')
      code = replace(
        code,
        'const editor = createEditorService',
        `
        if(saveSolid){
          const persist = workspace.persist
          workspace.persist = ()=>{persist();saveSolid()}
        }
        const editor = createEditorService`,
      )
      return "import {initial,connect} from 'virtual:solid';\n" + code
    }
  },
}
const { app: web, invalidateTemplates } = await startWebPreview(host, port + 1, origin)
process.chdir(root)
const server = await createServer({ root, server: { host, port, strictPort: true, cors: false }, plugins: [plugin] })
server.httpServer.once('close', () => web.close())
await server.listen()
console.log(origin + '/?project=open-scad-viewer')
