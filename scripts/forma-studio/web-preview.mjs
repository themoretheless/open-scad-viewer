import { sceneTemplate } from './web-scenes.mjs'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'
import { readFileSync } from 'node:fs'
import { createServer } from 'vite'
import { svetPlugin } from '../svet-vite-plugin.mjs'
import { compactWgslPlugin } from '../compact-wgsl.mjs'

// Keep the application and its storage on a separate loopback origin from Studio.
export async function startWebPreview(host, port, studioOrigin) {
  const root = fileURLToPath(new URL('../../', import.meta.url))
  const templates = new Map(
    [
      ['forma-studio/project/shell/Workbench.template.html', 'src/App.svt'],
      ['forma-studio/project/viewport/SolidWorkbench.template.html', 'src/features/DirectModeler.svt'],
    ].map(([template, owner]) => [resolve(root, template), resolve(root, owner)]),
  )
  const app = await createServer({
    root,
    configFile: false,
    cacheDir: 'node_modules/.vite-studio-preview',
    define: { __G1_SHARED_GEOMETRY_MODULE__: 'false' },
    server: {
      host,
      port,
      cors: false,
      watch: { ignored: ['**/forma-studio/project/**/*.html', '**/target/**', '**/output/**', '**/tmp/**'] },
    },
    plugins: [
      compactWgslPlugin(),

      {
        name: 'studio-web-preview',
        enforce: 'pre',
        transform(code, id) {
          for (const [template, owner] of templates)
            if (id === owner) {
              this.addWatchFile(template)
              return sceneTemplate(code, readFileSync(template, 'utf8'), owner.endsWith('/App.svt'))
            }
          if (id !== resolve(root, 'src/forma/runtime.ts')) return
          return code
            .replace('const ctx: FormaRenderContext = {', 'const ctx: FormaRenderContext = { studioRegion: ast.name,')
            .replace(
              'const attrs: Record<string, unknown> = {}',
              "const attrs: Record<string, unknown> = { 'data-studio-region': ctx.studioRegion }",
            )
        },
        transformIndexHtml(html) {
          const focus = readFileSync(new URL('./region-focus.mjs', import.meta.url), 'utf8').replace(
            'STUDIO_ORIGIN',
            JSON.stringify(studioOrigin),
          )
          return html.replace(
            '<script type="module" src="/src/registerServiceWorker.ts"></script>',
            () => '<script type="module">' + focus + '</script>',
          )
        },
      },
      svetPlugin(),
    ],
  })
  await app.listen()
  // Invalidate before notifying Studio, so the iframe always requests fresh compiled modules.
  const last = new Map([...templates.keys()].map(file => [file, readFileSync(file, 'utf8')]))
  function invalidateTemplates() {
    for (const [file, owner] of templates) {
      if (!app.httpServer.listening) return
      let source
      try {
        source = readFileSync(file, 'utf8')
      } catch {
        continue
      }
      if (last.get(file) === source) continue
      last.set(file, source)
      const graph = app.environments.client.moduleGraph
      for (const mod of graph.getModulesByFile(owner) ?? []) graph.invalidateModule(mod)
    }
  }
  return { app, invalidateTemplates }
}
