import { beforeAll, expect, it } from 'vitest'
import { applyDirectExtrusionProfile, type DirectExtrusionOptions } from '../src/app/directExtrusion'
import type { DirectBody, DirectDocument } from '../src/app/directModeling'
import { xyPlane } from '../src/app/directSketchGeometry'
import { surfaceReach, triangleSide } from '../src/app/extrudeUpToSurface'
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
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'

beforeAll(async () => {
  await warmGeometryKernel()
})

const body = (id: string, brep: NurbsBrep): DirectBody => {
  const { positions, indices } = tessellateNurbsBrep(brep, 16)
  return { id, name: id, mesh: { positions, indices }, brep }
}
/** A cylinder of radius 6 that lies along X at the given height. */
const pipe = (height: number) =>
  body(
    'pipe',
    transformNurbsBrep(createBrepCylinder(6, 40), [
      [0, 0, 1, -20],
      [1, 0, 0, 0],
      [0, 1, 0, height],
      [0, 0, 0, 1],
    ]),
  )
const square = (half: number) => [
  [-half, -half],
  [half, -half],
  [half, half],
  [-half, half],
]
const run = (target: DirectBody, half: number, options: Partial<DirectExtrusionOptions> = {}) =>
  applyDirectExtrusionProfile(
    {
      version: 1,
      bodies: [target],
      sketches: [{ id: 's', name: 'S', closed: true, points: square(half) }],
    } as unknown as DirectDocument,
    {
      sketchIds: ['s'],
      height: 1,
      offset: 0,
      operation: 'new',
      targetId: '',
      upToSurfaceId: 'pipe',
      id: 'x',
      ...options,
    },
  )
const volume = (model: NurbsBrep) => {
  expect(inspectNurbsBrep(model)).toMatchObject({ topologyValid: true, boundaryEdgeCount: 0 })
  return analyzeNurbsBrep(model, 1e-6).signedVolumeMm3
}
/** Under the cylinder: the box up to its axis without the part of the disc. */
const under = (half: number, height: number) =>
  2 * half * (2 * half * height - (half * Math.sqrt(36 - half * half) + 36 * Math.asin(half / 6)))

it.each([20, -20])(
  'C9: the end of an extrusion follows a cylinder at height %d',
  height => {
    const made = run(pipe(height), 3, { height: Math.sign(height) }).bodies.at(-1)!.brep!
    expect(made.bodies).toHaveLength(1)
    expect(volume(made)).toBeCloseTo(under(3, 20), 3)
  },
  120_000,
)

it('C9: a profile joined to the body that shapes its end leaves no gap', () => {
  const target = pipe(20)
  const joined = run(target, 3, { operation: 'union', targetId: 'pipe' }).bodies[0]!.brep!
  expect(joined.bodies).toHaveLength(1)
  expect(volume(joined)).toBeCloseTo(under(3, 20) + volume(target.brep!), 2)
}, 120_000)

it('C9: a body that does not cover the profile or lies on its plane is refused', () => {
  expect(() => run(pipe(20), 9)).toThrow(expect.objectContaining({ code: 'DIRECT_UP_TO_SURFACE' }))
  expect(() => run(pipe(0), 3)).toThrow(expect.objectContaining({ code: 'DIRECT_UP_TO_SURFACE' }))
  // It dips under the plane and would leave two slivers beside it.
  expect(() => run(pipe(5), 5)).toThrow(expect.objectContaining({ code: 'DIRECT_UP_TO_SURFACE' }))
}, 120_000)

it('C9: inside a hollow body the picked side decides where the extrusion goes', () => {
  const ball = body('pipe', createBrepSphere(20)),
    hollow = body('pipe', booleanNurbsBrep(createBrepSphere(20), createBrepSphere(12), 'difference'))
  const plane = xyPlane()
  expect(surfaceReach(plane, 0, hollow, 1)).toBeCloseTo(20, 6)
  expect(surfaceReach(plane, 0, hollow, -1)).toBeCloseTo(-20, 6)
  const sides = Array.from({ length: ball.mesh.indices.length / 3 }, (_, i) => triangleSide(plane, 0, ball, i))
  expect(new Set(sides)).toEqual(new Set([1, -1]))
  for (const height of [1, -1]) {
    const made = run(hollow, 3, { height }).bodies.at(-1)!.brep!
    expect(volume(made)).toBeGreaterThan(36 * 11.2)
    expect(volume(made)).toBeLessThan(36 * 12)
    const mean = made.vertices.reduce((sum, v) => sum + v.point[2]!, 0)
    expect(Math.sign(mean)).toBe(height)
  }
}, 120_000)

it('C9: a body that takes a part of the profile away between its corners is refused', () => {
  const tee = [
    [-2, -5],
    [2, -5],
    [2, 0],
    [6, 0],
    [6, 4],
    [-6, 4],
    [-6, 0],
    [-2, 0],
  ]
  const arm = createBrepBox([-8, -9, 10], [8, 8, 14])
  const up = (target: NurbsBrep) =>
    applyDirectExtrusionProfile(
      {
        version: 1,
        bodies: [body('pipe', target)],
        sketches: [{ id: 's', name: 'S', closed: true, points: tee }],
      } as unknown as DirectDocument,
      { sketchIds: ['s'], height: 1, offset: 0, operation: 'new', targetId: '', upToSurfaceId: 'pipe', id: 'x' },
    )
  expect(volume(up(arm).bodies.at(-1)!.brep!)).toBeCloseTo(10 * (4 * 5 + 12 * 4), 3)
  const bracket = booleanNurbsBrep(createBrepBox([-7, -9, -3], [7, 0, 12]), arm, 'union')
  expect(() => up(bracket)).toThrow(expect.objectContaining({ code: 'DIRECT_UP_TO_SURFACE' }))
}, 120_000)
