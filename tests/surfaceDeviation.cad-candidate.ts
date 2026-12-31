import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { rebuildNurbsSurfaceCertified } from '../src/kernel/nurbsFoundation'
import type { NurbsSurface } from '../src/kernel/nurbsSurface'
import { measureSurfaceDeviation, validSurfaceDeviation } from '../src/kernel/surfaceDeviation'

beforeAll(async () => {
  await warmGeometryKernel()
})
const wave: NurbsSurface = {
  degreeU: 3,
  degreeV: 1,
  knotsU: [0, 0, 0, 0, 1, 2, 3, 3, 3, 3],
  knotsV: [0, 0, 1, 1],
  controlPoints: [0, 4, 10, 18, 26, 30].map((x, i) => [
    [x, 0, i % 2 ? 1 : 0],
    [x, 12, i % 2 ? 1 : 0],
  ]),
  weights: Array.from({ length: 6 }, () => [1, 1]),
}

it('compares a rebuilt surface with the one before, both ways and within the proven bound', () => {
  const { surface, certificate } = rebuildNurbsSurfaceCertified(wave, 'u', 3, 12, 0.5)
  expect(certificate.accepted).toBe(true)
  const found = measureSurfaceDeviation({ a: wave, b: surface, parts: 4, tolerance: 1e-6 })
  expect(validSurfaceDeviation(4, found)).toBe(true)
  expect(validSurfaceDeviation(2, found)).toBe(false)
  for (const way of [found.there, found.back]) {
    expect(way.largest).toBeLessThanOrEqual(certificate.hausdorffErrorUpper + 1e-6)
    expect(way.regions.flat().every(r => r.aside === 0)).toBe(true)
  }
})

it('shows which part moved and to which side', () => {
  const moved = structuredClone(wave)
  moved.controlPoints[5]!.forEach(p => (p[2] = p[2]! + 0.2))
  const { there, back } = measureSurfaceDeviation({ a: moved, b: wave, parts: 4, tolerance: 1e-6 })
  expect(there.largest).toBeGreaterThan(0.15)
  expect(there.regions[0]!.every(r => r.above < 1e-5 && r.below < 1e-5)).toBe(true)
  expect(there.regions[3]!.every(r => r.above > 0.15 && r.below < 1e-5)).toBe(true)
  expect(back.regions[3]!.every(r => r.below > 0.1 && r.above < 1e-5)).toBe(true)
})
