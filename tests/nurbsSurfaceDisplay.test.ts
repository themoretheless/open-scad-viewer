import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildTextNurbsScene } from '../src/language/rushFrontendScene'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'

async function display(name: string, kind: 'surface' | 'patches' = 'surface') {
  const source = readFileSync('examples/rush/' + name + '.r', 'utf8')
  const g = compileRushFrontend(source)
  const result = buildOwnNurbs(g.document, { action: 'build' })
  if (!('mesh' in result) || !result.mesh) throw Error('Expected surface mesh')
  const m = result.mesh
  const scene = await buildTextNurbsScene(g.document)
  const shown = scene.meshes[0]!
  expect(shown.nativeGeometry?.kind).toBe(kind)
  expect(shown.faceIdsAuthoritative).toBe(true)
  expect(shown.indices.length).toBe(m.indices.length)
  if (m.faceIds) expect(Array.from(shown.faceIds!)).toEqual(Array.from(m.faceIds))
  const points: number[][] = [],
    normals: number[][] = []
  for (let i = 0; i < m.indices.length; i++) {
    const j = m.indices[i]! * 3
    const k = shown.indices[i]! * 6
    for (let c = 0; c < 3; c++)
      if (shown.vertices[k + c] !== Math.fround(m.positions[j + c]!)) throw Error('Changed corner position at ' + i)
    const n = Array.from(shown.vertices.subarray(k + 3, k + 6))
    if (!(Math.abs(Math.hypot(...n) - 1) < 2e-6)) throw Error('Expected a unit normal at ' + i)
    points.push(Array.from(shown.vertices.subarray(k, k + 3)))
    normals.push(n)
  }
  return { points, normals }
}

it.each(['cylinder-surface', 'circle-extrusion', 'sphere-surface'])(
  'uses the analytic %s normal across diagonals, seams and poles',
  async name => {
    const { points, normals } = await display(name)
    let worst = 0
    for (let i = 0; i < points.length; i++) {
      const xyz = points[i]!.slice()
      if (name !== 'sphere-surface') xyz[2] = 0
      const norm = Math.hypot(...xyz)
      const n = normals[i]!
      const direction =
        name === 'sphere-surface'
          ? 1
          : Math.sign(normals[0]!.reduce((s, x, c) => s + x * (c === 2 ? 0 : points[0]![c]!), 0))
      const error = Math.hypot(...n.map((x, k) => x - (direction * xyz[k]!) / norm))
      worst = Math.max(worst, error)
    }
    expect(worst).toBeLessThan(2e-6)
  },
)
it('retains the two distinct limiting normals at all three polyline corners, including a welded seam', async () => {
  const { points, normals } = await display('polyline-extrusion')
  for (const [x, y] of [
    [-10, -6],
    [10, -6],
    [6, 8],
  ] as const) {
    const expected = new Set<string>()
    points.forEach((p, i) => {
      if (p[0] === x && p[1] === y) expected.add(normals[i]!.map(v => Math.round(v * 1e5)).join(','))
    })
    expect(expected.size).toBe(2)
  }
})
it('keeps multiple normal directions at a cone apex instead of a fictitious smooth cap', async () => {
  const { points, normals } = await display('cone-surface')
  const directions = new Set<string>()
  points.forEach((p, i) => {
    if (p[0] === 0 && p[1] === 0) directions.add(normals[i]!.map(v => Math.round(v * 1e3)).join(','))
  })
  expect(directions.size).toBeGreaterThan(10)
})

it('uses the tangent cone normal of a sphere envelope on a patch set, including both seam sides', async () => {
  const { points, normals } = await display('sphere-envelope-surface', 'patches')
  let worst = 0
  points.forEach(([x, y], i) => {
    const n = normals[i]!
    const radius = Math.hypot(x!, y!)
    const radial = Math.sqrt(0.99) * -Math.sign(n[2]!)
    worst = Math.max(
      worst,
      Math.hypot(n[0]! - (radial * x!) / radius, n[1]! - (radial * y!) / radius, Math.abs(n[2]!) - 0.1),
    )
  })
  expect(worst).toBeLessThan(2e-6)
})

it('keeps the optical cap and rim normals separate at the welded ellipse', async () => {
  const { points, normals } = await display('optical-lens', 'patches')
  for (const z of [0, 1]) {
    const tilt: number[] = []
    points.forEach(([x, y, h], i) => {
      if (Math.abs(x! - 4) < 1e-7 && Math.abs(y!) < 1e-7 && h === z) tilt.push(Math.abs(normals[i]![2]!))
    })
    expect(Math.min(...tilt)).toBeLessThan(1e-6)
    expect(Math.max(...tilt)).toBeGreaterThan(0.5)
  }
})

it('chooses a bounded display resolution for a bare set even in ultra quality', async () => {
  const text = readFileSync('examples/rush/optical-lens.r', 'utf8')
  const doc = compileRushFrontend(text).document
  const { meshes } = await buildTextNurbsScene(doc, 'full', { exportQuality: 'ultra' })
  expect(meshes[0]!.nativeGeometry?.kind).toBe('patches')
  expect(meshes[0]!.indices.length / 3).toBeGreaterThan(250)
  expect(meshes[0]!.indices.length / 3).toBeLessThanOrEqual(20000)
})
