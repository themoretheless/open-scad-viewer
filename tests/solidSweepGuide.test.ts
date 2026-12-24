import { beforeAll, expect, it } from 'vitest'
import type { DirectDocument } from '../src/app/directModeling'
import { inspectNurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { bezierNurbsCurve, circleNurbsArc, circleNurbsCurve, polylineNurbsCurve } from '../src/kernel/nurbsConstructors'
import type { NurbsCurve } from '../src/kernel/nurbsCurve'
import { buildSolidSurface } from '../src/kernel/solidSurfaceConstruction'
import { sweepGuideFailure, sweepGuideText } from '../src/kernel/sweepGuide'

type Vec3 = [number, number, number]
beforeAll(async () => {
  await warmGeometryKernel()
})
/** A 4 × 2 rectangle; `at` places its own axes in space. */
const rectangle = (at: (x: number, y: number) => Vec3) =>
  polylineNurbsCurve([at(-2, -1), at(2, -1), at(2, 1), at(-2, 1), at(-2, -1)])
const flat = rectangle((x, y) => [x, y, 0])
const radial = rectangle((x, y) => [20 + x, 0, y])
const up = polylineNurbsCurve([
  [0, 0, 0],
  [0, 0, 20],
])
const line = (a: Vec3, b: Vec3) => polylineNurbsCurve([a, b])
const sweep = (profile: NurbsCurve, path: NurbsCurve, guide: NurbsCurve, guideScaled = false) => {
  const item = (id: string, curve: NurbsCurve) => ({ id, name: id, curve })
  const document = {
    version: 1,
    sketches: [],
    bodies: [],
    curves: [item('prof', profile), item('path', path), item('guide', guide)],
  } as DirectDocument
  return buildSolidSurface(document, {
    kind: 'nurbs-sweep',
    ids: ['prof', 'path'],
    id: 'a',
    reversed: [false, false],
    sweep: { mode: 'translation' } as never,
    body: { operation: 'new', targetId: '', name: 'A', tessellation: 4, guideId: 'guide', guideScaled },
  })
}
const body = (result: ReturnType<typeof sweep>) => {
  expect(result.error).toBe('')
  const found = result.document!.bodies[0]!
  expect(inspectNurbsBrep(found.brep!)).toMatchObject({ topologyValid: true, boundaryEdgeCount: 0 })
  return found.brep!.vertices.map(v => v.point as Vec3)
}
const corners = (points: Vec3[], keep: (p: Vec3) => boolean, expected: Vec3[]) => {
  const found = points.filter(keep)
  for (const q of expected)
    expect(Math.min(...found.map(p => Math.hypot(p[0] - q[0], p[1] - q[1], p[2] - q[2])))).toBeLessThan(1e-6)
}

it('turns the profile to the guide and grows it when asked', () => {
  // From (3,0) to (3,3): an eighth of a turn, and √2 times farther.
  const guide = line([3, 0, 0], [3, 3, 20])
  const half = Math.SQRT1_2
  const end = (size: number): Vec3[] => [
    [size * half, size * 3 * half, 20],
    [-size * half, -size * 3 * half, 20],
  ]
  const plain = sweep(flat, up, guide)
  corners(body(plain), p => p[2] > 19.9, end(1))
  corners(body(sweep(flat, up, guide, true)), p => p[2] > 19.9, end(Math.SQRT2))
  expect(plain.guideReport).toMatchObject({ nearestMm: 3 })
  expect(plain.guideReport!.farthestMm).toBeCloseTo(3 * Math.SQRT2, 9)
  expect(plain.guideReport!.deviationMm).toBeLessThanOrEqual(0.01)
})

it('follows a guide along an arc whichever way it was drawn', () => {
  const path = circleNurbsArc([0, 0, 0], [0, 0, 1], 20, 0, 90)
  const outer = (from: number, to: number) => circleNurbsArc([0, 0, 0], [0, 0, 1], 25, from, to)
  // The guide stays outside in the plane of the arc, so the profile never turns.
  for (const guide of [outer(0, 90), outer(90, -90)])
    corners(body(sweep(radial, path, guide)), p => Math.abs(p[0]) < 1e-6, [
      [0, 22, 1],
      [0, 18, -1],
    ])
})

it('closes a ring round a closed guide', () => {
  const ring = circleNurbsCurve([0, 0, 0], [0, 0, 1], 20)
  const points = body(sweep(radial, ring, circleNurbsCurve([0, 0, 4], [0, 0, 1], 20)))
  // The guide runs above the path: nothing turns against the start.
  corners(points, p => p[0] < -17 && Math.abs(p[1]) < 1e-6, [
    [-22, 0, 1],
    [-18, 0, -1],
  ])
})

it('names what is wrong with a guide and where', () => {
  const failure = (path: NurbsCurve, guide: NurbsCurve, profile = flat) => {
    const { document, error } = sweep(profile, path, guide)
    expect(document).toBeNull()
    return sweepGuideFailure(error)!
  }
  const short = failure(up, line([3, 0, 0], [3, 0, 12]))
  expect(short.kind).toBe('short')
  expect(short.part).toBeGreaterThan(0.6)
  expect(short.part).toBeLessThan(0.7)
  expect(sweepGuideText(short, true)).toMatch(/^Направляющая кончается раньше пути, на 6\d % его длины/)
  const start = failure(up, line([3, 0, 1.5], [3, 0, 20]))
  expect(start).toMatchObject({ kind: 'start', part: 0, gapMm: 1.5, at: [0, 0, 0] })
  expect(sweepGuideText(start, true)).toContain('до плоскости 1,5 мм')
  expect(sweepGuideText(start, false)).toContain('stops 1.5 mm away')
  const near = failure(up, line([3, 0, 0], [-3, 0, 20]))
  expect(near).toMatchObject({ kind: 'near', part: 0.5 })
  expect(near.at[2]).toBeCloseTo(10, 9)
  const arc = circleNurbsArc([0, 0, 0], [0, 0, 1], 20, 0, 90)
  // Beyond the centre of the arc the plane moves against the guide.
  expect(failure(arc, line([-5, -30, 0], [-5, 30, 0]), radial).kind).toMatch(/back|start|short/)
  const ring = circleNurbsCurve([0, 0, 0], [0, 0, 1], 20)
  expect(failure(ring, arc, radial).kind).toBe('open')
  const sharp = polylineNurbsCurve([
    [3, 0, 0],
    [3, 0, 10],
    [-3, 0.001, 10.001],
    [-3, 0, 20],
  ])
  expect(failure(up, sharp).kind).toBe('sharp')
  const bent = bezierNurbsCurve([
    [0, 0, 0],
    [0, 0, 10],
    [0, 4, 20],
  ])
  expect(sweep(flat, bent, line([3, 0, 0], [3, 0, 40])).error).toBe('')
})

it('asks for a path without corners', () => {
  const corner = polylineNurbsCurve([
    [0, 0, 0],
    [0, 0, 20],
    [20, 0, 20],
  ])
  expect(() => sweep(flat, corner, line([3, 0, 0], [3, 0, 40]))).toThrow('without corners')
})
