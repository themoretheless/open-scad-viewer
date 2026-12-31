import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { DirectInputError } from '../src/i18n/kernelErrors'
import type { DirectDocument } from '../src/app/directModeling'
import { importStepForWorkbench } from '../src/kernel/cadStepRouting'
import { exportDirectStepV3, importDirectStepV3 } from '../src/kernel/cadNurbsStep'
import { analyzeNurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { circleNurbsCurve } from '../src/kernel/nurbsConstructors'
import type { NurbsCurve } from '../src/kernel/nurbsCurve'
import { applySolidSweepBody, type SolidSweepBodyOptions } from '../src/kernel/solidSweepBody'

beforeAll(() => warmGeometryKernel())

const w = Math.SQRT1_2
/** 40 mm straight, a quarter turn of radius 15 and 30 mm straight, as one curve. */
const elbow: NurbsCurve = {
  degree: 2,
  knots: [0, 0, 0, 1, 1, 2, 2, 3, 3, 3],
  controlPoints: [
    [15, -40, 0],
    [15, -20, 0],
    [15, 0, 0],
    [15, 15, 0],
    [0, 15, 0],
    [-15, 15, 0],
    [-30, 15, 0],
  ],
  weights: [1, 1, 1, w, 1, 1, 1],
}
const spline: NurbsCurve = {
  degree: 3,
  knots: [0, 0, 0, 0, 1, 1, 1, 1],
  controlPoints: [
    [15, -40, 0],
    [15, -20, 0],
    [15, 0, 0],
    [0, 15, 0],
  ],
  weights: [1, 1, 1, 1],
}
const document = (path: NurbsCurve, radius = 5): DirectDocument => ({
  version: 1,
  sketches: [],
  bodies: [],
  curves: [
    { id: 'profile', name: 'Profile', curve: circleNurbsCurve([15, -40, 0], [0, 1, 0], radius) },
    { id: 'path', name: 'Path', curve: path },
  ],
})
const sweep = (source: DirectDocument, more: Partial<SolidSweepBodyOptions> = {}) =>
  applySolidSweepBody(source, {
    profileId: 'profile',
    pathId: 'path',
    operation: 'new',
    targetId: '',
    id: 'pipe',
    name: 'Pipe',
    ...more,
  }).bodies[0]!.brep!
const volume = (brep: Parameters<typeof analyzeNurbsBrep>[0]) => analyzeNurbsBrep(brep).signedVolumeMm3
const length = 70 + 7.5 * Math.PI

it('sweeps a full and a hollow pipe along lines and an arc exactly', () => {
  const full = sweep(document(elbow))
  expect(full.faces).toHaveLength(14)
  expect(volume(full)).toBeCloseTo(25 * Math.PI * length, 4)
  const pipe = sweep(document(elbow), { wall: 1 })
  expect(pipe.faces).toHaveLength(26)
  expect(volume(pipe)).toBeCloseTo(9 * Math.PI * length, 4)
  // The same body comes back from a STEP file.
  const back = importDirectStepV3(exportDirectStepV3(pipe).text).model
  expect(volume(back)).toBeCloseTo(9 * Math.PI * length, 4)
}, 120_000)

it('reads the same pipe from a file of another system', () => {
  // The elbow M4 of docs/qualification/nurbs-brep-2026-12-13/references/models.py, written by OCCT.
  const text = readFileSync(new URL('./fixtures/step-occt/M4-elbow.step', import.meta.url), 'utf8')
  const { bodies } = importStepForWorkbench(text)
  expect(bodies).toHaveLength(1)
  expect(volume(bodies[0]!.brep!)).toBeCloseTo(9 * Math.PI * length, 6)
}, 120_000)

it('keeps the other ways of sweeping and names what stands in the way of a wall', () => {
  const refusal = (path: NurbsCurve, more: Partial<SolidSweepBodyOptions>, radius?: number) => {
    try {
      sweep(document(path, radius), more)
    } catch (error) {
      if (error instanceof DirectInputError) return [error.code, error.field]
      throw error
    }
    return []
  }
  expect(sweep(document(spline)).faces.length).toBeGreaterThan(14)
  expect(refusal(spline, { wall: 1 })).toEqual(['DIRECT_SWEEP_WALL', 'sweepWall'])
  expect(refusal(elbow, { wall: 6 })).toEqual(['DIRECT_SWEEP_WALL', 'sweepWall'])
  expect(refusal(elbow, { wall: 1, twist: 30 })).toEqual(['DIRECT_SWEEP_WALL', 'sweepWall'])
  // The bend is tighter than the profile is wide.
  expect(refusal(elbow, {}, 16)[0]).toBe('DIRECT_SWEEP_PATH')
}, 120_000)
