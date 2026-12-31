import { expect, it } from 'vitest'
import { extrudeDirectSketch } from '../src/app/directModeling'
import { inspectPolygonMesh } from '../src/kernel/geometry/polygon'
import { latticeComponents, lightenSolids, spatialGraph, type LighteningOptions } from '../src/kernel/solidLightening'

const box = ([x, y, z]: number[]) =>
  extrudeDirectSketch(
    {
      id: 's',
      name: 'Box',
      closed: true,
      points: [
        [0, 0],
        [x!, 0],
        [x!, y!],
        [0, y!],
      ],
    },
    z!,
    '0',
  )
const options: LighteningOptions = {
  pattern: 'bcc',
  axis: 'z',
  cell: 10,
  rib: 2.4,
  rim: 0,
  bottom: 0,
  top: 0,
  seed: 1,
  jitter: 0,
  lineWidth: 0.45,
  perimeters: 3,
  skin: 0,
  step: 0.4,
}

/** Volume of round bars around the edges of the graph inside a box, by its own fine grid. */
function barsVolume(size: number[], { nodes, edges }: { nodes: number[][]; edges: number[][] }, radius: number) {
  const h = 0.2
  const n = size.map(s => Math.round(s / h))
  const bars = edges.map(([a, b]) => {
    const [x, y, z] = nodes[a!]! as [number, number, number]
    const [u, v, w] = nodes[b!]!.map((q, m) => q - nodes[a!]![m]!) as [number, number, number]
    return { x, y, z, u, v, w, d: u * u + v * v + w * w }
  })
  let inside = 0
  for (let i = 0; i < n[0]!; i++)
    for (let j = 0; j < n[1]!; j++)
      for (let k = 0; k < n[2]!; k++)
        for (const bar of bars) {
          const x = (i + 0.5) * h - bar.x
          const y = (j + 0.5) * h - bar.y
          const z = (k + 0.5) * h - bar.z
          const t = Math.min(1, Math.max(0, (x * bar.u + y * bar.v + z * bar.w) / bar.d))
          if ((x - t * bar.u) ** 2 + (y - t * bar.v) ** 2 + (z - t * bar.w) ** 2 > radius * radius) continue
          inside++
          break
        }
  return inside * h ** 3
}

it.each([
  ['bcc', [10, 10, 10]],
  ['bcc', [20, 20, 20]],
  ['octet', [10, 10, 10]],
  ['octet', [20, 10, 10]],
] as const)(
  '%s of %j keeps the volume of its bars, one piece and the bounds',
  (pattern, size) => {
    const body = box([...size])
    const set = { ...options, pattern }
    const graph = spatialGraph(body, set)
    const [made] = lightenSolids([body], set)
    const report = inspectPolygonMesh(made!.mesh)
    const bars = barsVolume([...size], graph, 1.2)
    expect(report.closed).toBe(true)
    expect(latticeComponents(made!, true)).toBe(1)
    // The mesh is an approximation with a step of 0.4 mm: two percent of the volume.
    expect(Math.abs(report.signedVolumeMm3 / bars - 1)).toBeLessThan(0.02)
    // Bars are cut at the walls of the body and reach all of them.
    const at = made!.mesh.positions
    for (let axis = 0; axis < 3; axis++) {
      const along = at.filter((_, i) => i % 3 === axis)
      expect(Math.min(...along)).toBeCloseTo(0, 6)
      expect(Math.max(...along)).toBeCloseTo(size[axis]!, 6)
    }
    // It is no exact body any more, so the export offers it as a mesh.
    expect('brep' in made! && made.brep).toBeFalsy()
  },
  240_000,
)

it('refuses bars thinner than the step and arrays beyond the limits before building them', () => {
  expect(() => lightenSolids([box([10, 10, 10])], { ...options, step: 1.5 })).toThrow(/step/i)
  const start = performance.now()
  expect(() => spatialGraph(box([60, 60, 60]), options)).toThrow('exceeds 125 nodes')
  expect(() => lightenSolids([box([40, 40, 40])], { ...options, cell: 20, step: 0.02 })).toThrow()
  expect(performance.now() - start).toBeLessThan(20_000)
})
