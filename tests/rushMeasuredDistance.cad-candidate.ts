import { readFileSync } from 'node:fs'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import type { SewnRelation } from '../src/kernel/solidDistance'
import type { ShellDistanceResult } from '../src/kernel/solidMeasurements'
import { warmLanguageKernel } from '../src/language/languages/kernel'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'

beforeAll(async () => {
  await Promise.all([warmLanguageKernel(), warmGeometryKernel()])
})
const swing = readFileSync('examples/rush/swing-lid.r', 'utf8')
const source = readFileSync('examples/rush/measured-distance.r', 'utf8')

function measured(text: string) {
  const built = buildOwnNurbs(compileRushFrontend(text).document, { action: 'build' })
  const { construction } = built.report as {
    construction: Record<
      string,
      { measurement?: { operation: string; report: ShellDistanceResult & { sewn: SewnRelation | null } } }
    >
  }
  return Object.values(construction).find(entry => entry.measurement?.operation === 'brep_measure_distance')!
    .measurement!.report
}

it('swings a lid past a post and stops when the gap is too small', () => {
  const built = (text: string) => buildOwnNurbs(compileRushFrontend(text).document, { action: 'build' })
  const open = built(swing)
  if (!('mesh' in open) || !open.mesh) throw Error('Expected the turned lid')
  const y = Array.from(open.mesh.positions.filter((_, i) => i % 3 === 1))
  expect(Math.max(...y)).toBeCloseTo(10, 5)
  const lifted = built(
    swing
      .replace('angle_deg:90,', 'origin_mm:[0mm,0mm,1mm],angle_deg:90,shift_mm:[0,0,20mm],')
      .replace('0.5mm)\nshow', '0.9mm)\nshow'),
  )
  if (!('mesh' in lifted) || !lifted.mesh) throw Error('Expected the lifted lid')
  expect(Math.min(...lifted.mesh.positions.filter((_, i) => i % 3 === 2))).toBeCloseTo(20, 5)
  expect(() => built(swing.replace('0.5mm)\nshow', '0.9mm)\nshow'))).toThrow(/Turn clearance unproved/)
})

it('measures to the rim of a hole, not to the plane that was cut away', () => {
  const { distanceIntervalMm, converged, containment, sewn } = measured(source)
  expect(converged).toBe(true)
  // The edges of a cylinder and a sphere are rounded, so their boundaries were measured.
  expect(containment).toBe('not-classified')
  expect(sewn).toMatchObject({ overlap: false, inner: null })
  // From (1, 0, 4) to the rim point (4, 0, 0) is 5 mm; the ball takes 1 mm of it. The plane is 3 mm away.
  expect(distanceIntervalMm![0]).toBeLessThanOrEqual(4)
  expect(distanceIntervalMm![1]).toBeGreaterThanOrEqual(4)
  expect(distanceIntervalMm![1] - distanceIntervalMm![0]).toBeLessThanOrEqual(0.01)
})

it('refuses a third body', () => {
  expect(() => compileRushFrontend(source.replace('(ball,', '(ball,plate,'))).toThrow(/exactly two solids/)
})
