// File, worker and browser objects stay in their host. The Solid document edits run in Rust.
let loading
export function loadSolidActions() {
  loading ??= import('../generated/forma-solid/solid.js')
    .then(async module => {
      const asset = new URL('../generated/forma-solid/solid_bg.wasm', import.meta.url)
      if (asset.protocol === 'file:' && globalThis.process?.versions?.node) {
        const { readFile } = globalThis.process.getBuiltinModule('node:fs/promises')
        await module.default({ module_or_path: await readFile(asset) })
      } else {
        await module.default({ module_or_path: asset })
      }
      return module
    })
    .catch(error => {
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
