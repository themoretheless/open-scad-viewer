/** Development/test only. Stage both the HTTP and embedded copies in the
 * ignored Cargo target directory. Never mutate generated or published files. */
import { createHash } from 'node:crypto'
import { mkdirSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { packGeometryKernel } from './pack-geometry-kernel.mjs'
import { packLanguageKernel } from './pack-language-kernel.mjs'

const directory = 'crates/target/wasm32-unknown-unknown/release'
function stage(source, kind, limit, pack) {
  const bytes = readFileSync(source)
  if (bytes.length > limit * 1024 * 1024) throw new Error(kind + ' candidate exceeds the delivery limit')
  const module = new WebAssembly.Module(bytes)
  if (WebAssembly.Module.imports(module).length) throw new Error('CAD candidates cannot import external code')
  const exports = WebAssembly.Module.exports(module)
  for (const name of ['memory', 'abi_alloc', 'abi_free', 'abi_request']) {
    if (!exports.some(entry => entry.name === name && entry.kind === (name === 'memory' ? 'memory' : 'function')))
      throw new Error('Missing ' + kind + ' export ' + name)
  }
  const sha256 = createHash('sha256').update(bytes).digest('hex')
  const staged = resolve('crates/target/cad-candidates', kind, sha256)
  mkdirSync(staged, { recursive: true })
  pack(bytes, staged, staged)
  for (const file of [kind + '-kernel.wasm', 'kernel_bg.wasm']) {
    if (!bytes.equals(readFileSync(resolve(staged, file)))) throw new Error('Staged ' + kind + ' kernel mismatch')
  }
  return { staged, bytes, sha256 }
}

export function stageCadCandidate(source = process.env.OSV_CAD_CANDIDATE || directory + '/geometry-candidate.wasm') {
  return stage(source, 'geometry', 20, packGeometryKernel)
}

export function stageLanguageCandidate(
  source = process.env.OSV_LANGUAGE_CANDIDATE || directory + '/language-candidate.wasm',
) {
  return stage(source, 'language', 16, packLanguageKernel)
}

export function cadCandidatePlugin({ browserPreview = false } = {}) {
  const modules = new Map()
  const routes = new Map()
  function register(kind, generated, candidate) {
    console.log('Unpublished ' + kind + ' kernel ' + candidate.sha256)
    routes.set('/wasm/' + kind + '-kernel.wasm', candidate.bytes)
    for (const file of ['identity.ts', 'bytes.ts'])
      modules.set(resolve(generated, file), resolve(candidate.staged, file))
  }
  return {
    name: 'unpublished-cad-kernel',
    enforce: 'pre',
    config(_config, { command }) {
      if (command !== 'serve') throw new Error('The CAD candidate is only for local development and tests')
      const preview = {}
      if (browserPreview) {
        const geometry = readFileSync(process.env.OSV_CAD_CANDIDATE || directory + '/geometry-candidate.wasm')
        preview.__OSV_BROWSER_CAD_PREVIEW_SHA256__ = JSON.stringify(createHash('sha256').update(geometry).digest('hex'))
      }
      return {
        define: { ...preview, __OSV_STAGED_CAD_KERNELS__: 'true', 'import.meta.env.OSV_CAD_CANDIDATE_ACTIVE': 'true' },
      }
    },
    configResolved(config) {
      if (config.command !== 'serve') throw new Error('The CAD candidate is only for local development and tests')
      register('geometry', 'src/generated/geometry-kernels', stageCadCandidate())
      register('language', 'src/generated/language-kernel', stageLanguageCandidate())
    },
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const bytes = routes.get(req.url?.split('?')[0])
        if (!bytes || !['GET', 'HEAD'].includes(req.method)) return next()
        res.setHeader('Content-Type', 'application/wasm')
        res.setHeader('Content-Length', bytes.length)
        res.setHeader('Cache-Control', 'no-store')
        res.end(req.method === 'HEAD' ? undefined : bytes)
      })
    },
    load(id) {
      const file = modules.get(resolve(id.split('?')[0]))
      return file ? readFileSync(file, 'utf8') : null
    },
  }
}
