import { it, expect, beforeAll } from 'vitest'
import { bezierNurbsCurve, circleNurbsArc, circleNurbsCurve, polylineNurbsCurve } from '../src/kernel/nurbsConstructors'
import { applySolidSweepBody } from '../src/kernel/solidSweepBody'
import { sampleSweepPath } from '../src/kernel/solidSweepSmoothPath'
import { DirectInputError } from '../src/i18n/kernelErrors'
import { inspectNurbsBrep } from '../src/kernel/geometry/brep'
import * as geometryKernel from '../src/kernel/geometry/kernel'
import type { DirectDocument } from '../src/app/directModeling'
import type { NurbsCurve } from '../src/kernel/nurbsCurve'

type Vec3 = [number, number, number]
beforeAll(async () => {
  await geometryKernel.warmGeometryKernel()
})
/** A 4 × 2 rectangle; `at` places its own axes in space. */
const rectangle = (at: (x: number, y: number) => Vec3) =>
  polylineNurbsCurve([at(-2, -1), at(2, -1), at(2, 1), at(-2, 1), at(-2, -1)])
const flat = rectangle((x, y) => [x, y, 0])
const radial = rectangle((x, y) => [20 + x, 0, y])
const line = polylineNurbsCurve([
  [0, 0, 0],
  [0, 0, 20],
])
const bent = bezierNurbsCurve([
  [0, 0, 0],
  [0, 0, 10],
  [0, 0, 20],
])
const document = (profile: NurbsCurve, path: NurbsCurve, bodies: DirectDocument['bodies'] = []) =>
  ({
    version: 1,
    sketches: [],
    bodies,
    curves: [
      { id: 'prof', name: 'Profile', curve: profile },
      { id: 'path', name: 'Path', curve: path },
    ],
  }) as DirectDocument
const options = { profileId: 'prof', pathId: 'path', targetId: '', id: 'a', name: 'A', tessellation: 4 }
const sweep = (profile: NurbsCurve, path: NurbsCurve, twist: number) =>
  applySolidSweepBody(document(profile, path), { ...options, operation: 'new', twist }).bodies[0]!
const volume = ({ positions: p, indices }: { positions: ArrayLike<number>; indices: ArrayLike<number> }) => {
  let v = 0
  for (let i = 0; i < indices.length; i += 3) {
    const [a, b, c] = [indices[i]! * 3, indices[i + 1]! * 3, indices[i + 2]! * 3] as Vec3
    v +=
      p[a]! * (p[b + 1]! * p[c + 2]! - p[b + 2]! * p[c + 1]!) -
      p[a + 1]! * (p[b]! * p[c + 2]! - p[b + 2]! * p[c]!) +
      p[a + 2]! * (p[b]! * p[c + 1]! - p[b + 1]! * p[c]!)
  }
  return Math.abs(v / 6)
}
const vertices = (positions: ArrayLike<number>) =>
  Array.from({ length: positions.length / 3 }, (_, i): Vec3 => [
    positions[3 * i]!,
    positions[3 * i + 1]!,
    positions[3 * i + 2]!,
  ])
const refusal = (fn: () => unknown) => {
  try {
    fn()
  } catch (error) {
    return error instanceof DirectInputError ? [error.code, error.field] : String(error)
  }
  return 'no error'
}

it.each([
  ['polyline', line],
  ['smooth', bent],
])('turns the profile right-handed about a %s path', (_, path) => {
  const body = sweep(flat, path, 30)
  expect(inspectNurbsBrep(body.brep!)).toMatchObject({ topologyValid: true, boundaryEdgeCount: 0 })
  const angle = Math.atan2(1, 2) + Math.PI / 6
  const corner: Vec3 = [Math.sqrt(5) * Math.cos(angle), Math.sqrt(5) * Math.sin(angle), 20]
  const gap = Math.min(
    ...vertices(body.mesh.positions).map(q => Math.hypot(q[0] - corner[0], q[1] - corner[1], q[2] - corner[2])),
  )
  expect(gap).toBeLessThan(1e-9)
})

it.each([
  ['polyline', line, 360],
  ['smooth', bent, 360],
  ['polyline', line, -720],
])('keeps the volume of the straight body on a %s path', (_, path, twist) => {
  // The shown mesh splits each turning wall into flat triangles, which costs about one percent.
  expect(Math.abs(volume(sweep(flat, path, twist).mesh) / 160 - 1)).toBeLessThan(0.015)
})

it('carries the twist round the corner of a polyline', () => {
  const corner = polylineNurbsCurve([
    [0, 0, 0],
    [0, 0, 20],
    [20, 0, 20],
  ])
  const body = sweep(flat, corner, 90)
  expect(inspectNurbsBrep(body.brep!)).toMatchObject({ topologyValid: true, boundaryEdgeCount: 0 })
  expect(volume(body.mesh) / 320).toBeCloseTo(1, 1)
})

it('twists along an arc and keeps the end cap normal to it', () => {
  const body = sweep(radial, circleNurbsArc([0, 0, 0], [0, 0, 1], 20, 0, 90), 90)
  expect(inspectNurbsBrep(body.brep!)).toMatchObject({ topologyValid: true, boundaryEdgeCount: 0 })
  const cap = vertices(body.mesh.positions).filter(q => Math.abs(q[0]) < 1e-9)
  // A quarter turn stands the long side of the rectangle upright.
  expect(Math.max(...cap.map(q => q[2]))).toBeCloseTo(2, 6)
  expect(Math.max(...cap.map(q => q[1]))).toBeCloseTo(21, 6)
})

it('closes a ring after whole turns and refuses a part of one', () => {
  const ring = circleNurbsCurve([0, 0, 0], [0, 0, 1], 20)
  const body = sweep(radial, ring, 360)
  expect(inspectNurbsBrep(body.brep!)).toMatchObject({ topologyValid: true, boundaryEdgeCount: 0 })
  expect(volume(body.mesh) / (2 * Math.PI * 20 * 8)).toBeCloseTo(1, 1)
  expect(refusal(() => sweep(radial, ring, 90))).toEqual(['DIRECT_SWEEP_TURNS', 'sweepTwist'])
})

it('refuses an angle outside the range and one the kernel cannot prove', () => {
  expect(refusal(() => sweep(flat, line, 3601))).toEqual(['DIRECT_SWEEP_TWIST', 'sweepTwist'])
  expect(refusal(() => sweep(flat, line, Number.NaN))).toEqual(['DIRECT_SWEEP_TWIST', 'sweepTwist'])
  const tight = { ...options, operation: 'new' as const, twist: 3600, pathTolerance: 0.0001 }
  expect(refusal(() => applySolidSweepBody(document(flat, line), tight))).toEqual(['DIRECT_SWEEP_TWIST', 'sweepTwist'])
})

it('sets the stations of a smooth path by the twist, not only by its bends', () => {
  const plain = sampleSweepPath(bent, 2.3, ['path']).points.length
  const twisted = sampleSweepPath(bent, 2.3, ['path'], 0.01, 4 * Math.PI).points
  expect(twisted.length).toBeGreaterThan(plain)
  const step = Math.max(...twisted.slice(1).map((q, i) => q[2] - twisted[i]![2]))
  expect(2.3 * (1 - Math.cos((4 * Math.PI * step) / 20 / 2))).toBeLessThanOrEqual(0.01)
})
