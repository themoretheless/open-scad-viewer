import { compileTextRust } from '../../src/services/geometryRustKernel'
import { compileRushGraph } from '../../src/language/rushGraph'
import { parseOpenSCAD } from '../../src/language/openscadParser'
import { readFileSync } from 'node:fs'
type Node = {
  id: string
  input?: string
  base?: string
  inputs?: string[]
  subtract?: string[]
  then?: string
  else?: string
}
const g = compileTextRust(readFileSync('examples/skadis-box/skadis-dovetail.rush.scad', 'utf8')) as {
  nodes: Node[]
  parameters: unknown[]
}
for (const root of ['n23', 'n35', 'n55', 'n50', 'n56', 'n54', 'n57', 'n80', 'n83', 'n73', 'n84', 'n95']) {
  const reachable = new Set<string>()
  function visit(id: string) {
    if (reachable.has(id)) return
    reachable.add(id)
    const n = g.nodes.find(n => n.id === id)!
    for (const child of [n.input, n.base, ...(n.inputs ?? []), ...(n.subtract ?? []), n.then, n.else].filter(
      child => child !== undefined,
    ))
      visit(child)
  }
  visit(root)
  try {
    const c = compileRushGraph({
      language: 'rush/ir-1',
      units: 'mm',
      nodes: g.nodes.filter(n => reachable.has(n.id)),
      parameters: g.parameters,
      root,
      segments: 40,
    })
    const start = performance.now()
    const r = await parseOpenSCAD(c.source)
    console.log(
      root,
      Math.round(performance.now() - start),
      r.volume,
      r.meshes.map(m => m.indices.length / 3),
    )
  } catch (e) {
    console.log(root, String(e))
  }
}
