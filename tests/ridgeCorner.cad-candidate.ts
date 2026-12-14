import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { ridgeCorner, tessellateNurbsBrep, type RidgeFillet, type RidgeStock } from '../src/kernel/geometry/brep'
import { exportDirectStepV9, importDirectStepV9 } from '../src/kernel/cadNurbsStep'
import { ridgeStock } from './helpers/cadKernelFixtures'

const stock = ridgeStock as RidgeStock
const plan: RidgeFillet = { radiiMm: [7, 1, 8, 0.75], transitionMm: [3, 8], trimToWalls: true }
beforeAll(async () => {
  await warmGeometryKernel()
})

it('checks every arm, clipping boundary and replay against the original stock', () => {
  const source = ridgeCorner({ action: 'stock', stock }).model
  const request = { source, stock, plan }
  const { model, report } = ridgeCorner({ ...request, action: 'round' })
  expect(report.volumeMm3).toBeCloseTo(5421.409181459665, 8)
  expect(report.clippedEnds).toEqual([0, 2])
  expect(report.arms.map(a => a.requestedRadiusMm)).toEqual(plan.radiiMm)
  expect(report.smoothEdges).toHaveLength(80)
  const replay = ridgeCorner({ ...request, action: 'verify', model })
  expect(replay.model).toEqual(model)
  expect(replay.report).toEqual(report)
  const revised = structuredClone(model)
  revised.faces[1]!.surface.controlPoints[0]![0]![2]! += 1e-5
  expect(() => ridgeCorner({ ...request, action: 'verify', model: revised })).toThrow()
  expect(() => ridgeCorner({ ...request, action: 'round', plan: { ...plan, trimToWalls: false } })).toThrow()
})

it('produces a closed selectable mesh with a facet for every patch', () => {
  const { model, report } = ridgeCorner({ action: 'round', stock, plan })
  const coarse = tessellateNurbsBrep(model, 4)
  const fine = tessellateNurbsBrep(model, 12)
  for (const m of [coarse, fine]) {
    expect(m.report.closed).toBe(true)
    expect(new Set(m.topologyFaceIds)).toEqual(new Set(model.topologyIds!.faces))
    expect(m.faceIds.length * 3).toBe(m.indices.length)
    expect(m.report.signedVolumeMm3).toBeGreaterThan(0)
  }
  const error = (v: number) => Math.abs(v - report.volumeMm3)
  expect(fine.indices.length).toBeGreaterThan(coarse.indices.length)
  expect(error(fine.report.signedVolumeMm3)).toBeLessThan(error(coarse.report.signedVolumeMm3))
  expect(error(fine.report.signedVolumeMm3)).toBeLessThan(0.001 * report.volumeMm3)
})

it.each(['mm', 'cm', 'in', 'm'] as const)('reopens trimmed patches with stable topology in %s', units => {
  const { model } = ridgeCorner({ action: 'round', stock, plan })
  const { text } = exportDirectStepV9(model, units)
  const copy = importDirectStepV9(text)
  expect(copy.model.topologyIds).toEqual(model.topologyIds)
  expect(copy.model.shells[0]!.closed).toBe(true)
  expect(tessellateNurbsBrep(copy.model, 8).report.closed).toBe(true)
})
