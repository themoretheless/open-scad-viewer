// File, worker and browser objects stay in their host. The Solid document edits and unified generators run in Rust.
import * as solidModule from '../generated/forma-solid/solid.js'

let initialized = false
let loading

export function getSolidKernelSync() {
  if (initialized) return solidModule
  if (globalThis.process?.versions?.node) {
    const { readFileSync } = globalThis.process.getBuiltinModule('node:fs')
    const { fileURLToPath } = globalThis.process.getBuiltinModule('node:url')
    const { dirname, join } = globalThis.process.getBuiltinModule('node:path')
    const wasmPath = join(dirname(fileURLToPath(import.meta.url)), '../generated/forma-solid/solid_bg.wasm')
    solidModule.initSync({ module: readFileSync(wasmPath) })
    initialized = true
    return solidModule
  }
  throw new Error('Forma Solid WASM kernel is not initialized yet; await loadSolidActions() at startup.')
}

export function loadSolidActions() {
  if (initialized) return Promise.resolve(solidModule)
  loading ??= (async () => {
    if (globalThis.process?.versions?.node) {
      const { readFile } = globalThis.process.getBuiltinModule('node:fs/promises')
      const { fileURLToPath } = globalThis.process.getBuiltinModule('node:url')
      const { dirname, join } = globalThis.process.getBuiltinModule('node:path')
      const wasmPath = join(dirname(fileURLToPath(import.meta.url)), '../generated/forma-solid/solid_bg.wasm')
      await solidModule.default({ module_or_path: await readFile(wasmPath) })
    } else {
      const asset = new URL('../generated/forma-solid/solid_bg.wasm', import.meta.url)
      await solidModule.default({ module_or_path: asset })
    }
    initialized = true
    return solidModule
  })().catch(error => {
    loading = undefined
    throw error
  })
  return loading
}

export async function connectedEdgeChain(edges, seeds) {
  const kernel = await loadSolidActions()
  const endpoints = edges.map(({ a, b }) => [a, b])
  return JSON.parse(kernel.connectedEdgeChain(JSON.stringify(endpoints), JSON.stringify(seeds)))
}

export async function editSolidSurfaces(prepare, document, reference, edited, options) {
  const kernel = await loadSolidActions()
  const surfaces = (document.surfaces ?? []).filter(o => o.id === reference || o.id === edited)
  const input = surfaces.map(({ id, surface }) => ({ id, surface }))
  const result = JSON.parse(
    kernel.surfaceEdit(prepare, JSON.stringify(input), reference, edited, JSON.stringify(options)),
  )
  const next = structuredClone(document)
  for (const edit of result.edits) {
    const target = next.surfaces.find(o => o.id === edit.id)
    target.surface = edit.surface
  }
  return prepare
    ? { document: next, report: result.report, basis: result.basis }
    : { document: next, report: result.report, candidate: result.candidate }
}
