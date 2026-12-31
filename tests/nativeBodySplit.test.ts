import { it, expect } from 'vitest'
import { splitSolid } from '../src/app/directSolidTools'
import { readFileSync } from 'node:fs'
import {
  analyzeNurbsBrep,
  booleanNurbsBrep,
  createBrepBox,
  createBrepCylinder,
  createBrepSphere,
  inspectNurbsBrep,
  tessellateNurbsBrep,
  transformNurbsBrep,
  type NurbsBrep,
} from '../src/kernel/geometry/brep'
import { importStepForWorkbench } from '../src/kernel/cadStepRouting'
import { bounds } from '../src/kernel/cadWorkbench'
import { extrudePolygonProfile, inspectPolygonMesh } from '../src/kernel/geometry/polygon'
const body = () => {
  const brep = createBrepBox([0, 0, 0], [10, 10, 10])
  return { id: 'stock', name: 'Stock', brep, mesh: tessellateNurbsBrep(brep, 1) }
}
it('splits retained B-rep into oriented positive and negative halves with matching display meshes', () => {
  const input = body(),
    before = JSON.stringify(input)
  const [positive, negative] = splitSolid(input, [0, 0, 2], 4)
  expect(positive.id).toBe('stock')
  expect(negative.id).toBe('stock-split')
  expect(positive.name).toBe('Stock · +')
  expect(negative.name).toBe('Stock · −')
  for (const [part, min, max] of [
    [positive, [0, 0, 4], [10, 10, 10]],
    [negative, [0, 0, 0], [10, 10, 4]],
  ] as const) {
    const b = bounds([part])
    b.min.forEach((x, k) => expect(x).toBeCloseTo(min[k], 10))
    b.max.forEach((x, k) => expect(x).toBeCloseTo(max[k], 10))
  }
  for (const [part, volume] of [
    [positive, 600],
    [negative, 400],
  ] as const) {
    expect(analyzeNurbsBrep(part.brep!).signedVolumeMm3).toBeCloseTo(volume, 8)
    expect(inspectPolygonMesh(part.mesh).signedVolumeMm3).toBeCloseTo(volume, 8)
    expect(bounds([{ ...part, mesh: { positions: part.brep!.vertices.flatMap(v => v.point), indices: [] } }])).toEqual(
      bounds([part]),
    )
  }
  expect(JSON.stringify(input)).toBe(before)
  const again = splitSolid(positive, [0, 0, 1], 7)
  again.forEach(p => expect(analyzeNurbsBrep(p.brep!).signedVolumeMm3).toBeCloseTo(300, 8))
})
it('preserves signed-distance semantics for oblique axes and admits equivalent extreme scales', () => {
  const input = body(),
    parts = splitSolid(input, [1, 1, 1], 8)
  expect(parts.reduce((s, p) => s + analyzeNurbsBrep(p.brep!).signedVolumeMm3, 0)).toBeCloseTo(1000, 7)
  for (const [i, part] of parts.entries())
    for (const v of part.brep!.vertices) {
      const d = v.point.reduce((a, b) => a + b, 0) / Math.sqrt(3) - 8
      expect(i === 0 ? d >= -1e-8 : d <= 1e-8).toBe(true)
    }
  const standard = splitSolid(input, [0, 0, 1], 4)
  for (const z of [Number.MIN_VALUE, Number.MAX_VALUE]) expect(splitSolid(input, [0, 0, z], 4)).toEqual(standard)
})
it('refuses planes that miss the body and malformed ones', () => {
  const input = body(),
    before = JSON.stringify(input)
  for (const offset of [-1, 0, 10, 11]) expect(() => splitSolid(input, [0, 0, 1], offset)).toThrow()
  expect(() => splitSolid(input, [0, 0, 0], 4)).toThrow('Zero direction')
  expect(JSON.stringify(input)).toBe(before)
})
const cylinder = (radius: number, height: number, at: [number, number, number]) =>
  transformNurbsBrep(createBrepCylinder(radius, height), [
    [1, 0, 0, at[0]],
    [0, 1, 0, at[1]],
    [0, 0, 1, at[2]],
    [0, 0, 0, 1],
  ])
/** Volumes of the parts above and below the plane, both on their own side of it. */
function halves(brep: NurbsBrep, normal: [number, number, number], offset: number) {
  const input = { id: 'part', name: 'Part', brep, mesh: tessellateNurbsBrep(brep, 4) },
    before = JSON.stringify(input)
  const parts = splitSolid(input, normal, offset)
  expect(JSON.stringify(input)).toBe(before)
  parts.forEach((part, i) => {
    expect(inspectNurbsBrep(part.brep!)).toMatchObject({ topologyValid: true })
    for (const v of part.brep!.vertices) {
      const d = v.point.reduce((sum, x, k) => sum + x * normal[k]!, 0) / Math.hypot(...normal) - offset
      expect(i === 0 ? d : -d).toBeGreaterThan(-1e-6)
    }
  })
  return parts.map(p => analyzeNurbsBrep(p.brep!).signedVolumeMm3)
}
it('cuts bodies with curved walls, bores and cavities by a plane', () => {
  const sum = (volumes: number[]) => volumes.reduce((a, b) => a + b)
  // A plate with a bore, through the bore and off its axis.
  const plate = booleanNurbsBrep(createBrepBox([0, 0, 0], [80, 50, 12]), cylinder(5, 32, [20, 25, -10]), 'difference')
  const whole = 48000 - 300 * Math.PI
  const [right, left] = halves(plate, [1, 0, 0], 20)
  expect(left).toBeCloseTo(12000 - 150 * Math.PI, 5)
  expect(right).toBeCloseTo(36000 - 150 * Math.PI, 5)
  const [above] = halves(plate, [1, 0, 0], 22)
  // The segment of the circle beyond the plane.
  const segment = 25 * Math.acos(2 / 5) - 2 * Math.sqrt(21)
  expect(above).toBeCloseTo(12 * (58 * 50 - segment), 5)
  expect(sum(halves(plate, [1, 2, 3], 30))).toBeCloseTo(whole, 4)

  const ball = halves(createBrepSphere(2), [0, 0, 1], 1)
  expect(ball[0]).toBeCloseTo((Math.PI * 5) / 3, 6)
  expect(ball[1]).toBeCloseTo(9 * Math.PI, 6)
  const tube = booleanNurbsBrep(createBrepCylinder(5, 20), cylinder(3, 22, [0, 0, -1]), 'difference')
  halves(tube, [1, 0, 0], 0).forEach(v => expect(v).toBeCloseTo(160 * Math.PI, 5))

  const cavity = booleanNurbsBrep(
    createBrepBox([0, 0, 0], [20, 20, 20]),
    createBrepBox([5, 5, 5], [15, 15, 15]),
    'difference',
  )
  expect(halves(cavity, [0, 0, 1], 10)).toEqual([expect.closeTo(3500, 6), expect.closeTo(3500, 6)])
  expect(halves(cavity, [0, 0, 1], 2)).toEqual([expect.closeTo(6200, 6), expect.closeTo(800, 6)])
  // The plane leaves two separate legs above.
  const fork = booleanNurbsBrep(
    createBrepBox([0, 0, 0], [30, 10, 20]),
    createBrepBox([10, -1, 10], [20, 11, 21]),
    'difference',
  )
  expect(halves(fork, [0, 0, 1], 15)).toEqual([expect.closeTo(1000, 6), expect.closeTo(4000, 6)])
  const outside = { id: 'part', name: 'Part', brep: plate, mesh: tessellateNurbsBrep(plate, 4) }
  for (const offset of [-1, 0, 80, 90]) expect(() => splitSolid(outside, [1, 0, 0], offset)).toThrow(/must intersect/)
}, 120000)
it('cuts an imported part in both directions', () => {
  const model = importStepForWorkbench(readFileSync('crates/cad-step/tests/fixtures/nist-ctc-01-ap242-e1.stp', 'utf8'))
    .bodies[0]!.brep!
  const whole = analyzeNurbsBrep(model).signedVolumeMm3
  const points = model.vertices.map(v => v.point)
  for (const k of [0, 1, 2]) {
    const along = points.map(p => p[k]!)
    const at = Math.min(...along) * 0.44 + Math.max(...along) * 0.56
    const volumes = halves(model, [0, 1, 2].map(i => +(i === k)) as [number, number, number], at)
    expect(volumes[0]! + volumes[1]!).toBeCloseTo(whole, -Math.log10(whole * 1e-7))
  }
  // A blind hole of radius 10 stands at x = 30.
  expect(() => halves(model, [1, 0, 0], 40)).toThrow('touches a hole or a hollow along a line')
}, 300000)
it('splits mesh bodies natively with signed-distance planes, conserved volume and atomic refusal', () => {
  const { brep: _, ...input } = body(),
    before = JSON.stringify(input)
  for (const [normal, offset, volumes] of [
    [[0, 0, 1], 4, [600, 400]],
    [[1, 0, 0], 3, [700, 300]],
    [[1, 1, 0], Math.SQRT2 * 5, [500, 500]],
  ] as const) {
    const parts = splitSolid(input, [...normal], offset)
    parts.forEach((part, i) => {
      expect(part.brep).toBeUndefined()
      const report = inspectPolygonMesh(part.mesh)
      expect(report.closed).toBe(true)
      expect(report.signedVolumeMm3).toBeCloseTo(volumes[i], 6)
      for (let j = 0; j < part.mesh.positions.length; j += 3) {
        const d = normal.reduce((sum, x, k) => sum + x * part.mesh.positions[j + k], 0) / Math.hypot(...normal) - offset
        expect(i === 0 ? d >= -1e-6 : d <= 1e-6).toBe(true)
      }
    })
  }
  const standard = splitSolid(input, [0, 0, 1], 4)
  for (const z of [Number.MIN_VALUE, Number.MAX_VALUE]) expect(splitSolid(input, [0, 0, z], 4)).toEqual(standard)
  for (const offset of [-1, 0, 10, 11, Infinity]) expect(() => splitSolid(input, [0, 0, 1], offset)).toThrow()
  expect(() => splitSolid(input, [0, 0, 0], 4)).toThrow()
  expect(() => splitSolid({ ...input, mesh: { positions: [], indices: [] } }, [0, 0, 1], 4)).toThrow()
  expect(JSON.stringify(input)).toBe(before)
  expect(splitSolid(input, [0, 0, 1], 4)).toEqual(standard)
})

it('retains concave mesh splitting with independently known half volumes', () => {
  const mesh = extrudePolygonProfile(
    {
      outer: [
        [0, 0],
        [20, 0],
        [20, 10],
        [10, 10],
        [10, 20],
        [0, 20],
      ],
    },
    [0, 0, 5],
  )
  const input = { id: 'concave', name: 'L', mesh },
    before = JSON.stringify(input)
  const parts = splitSolid(input, [1, 0, 0], 15)
  ;[250, 1250].forEach((volume, i) => {
    const report = inspectPolygonMesh(parts[i].mesh)
    expect(report.closed).toBe(true)
    expect(report.signedVolumeMm3).toBeCloseTo(volume, 6)
  })
  expect(JSON.stringify(input)).toBe(before)
})
