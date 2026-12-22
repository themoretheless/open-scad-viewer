import { readFileSync } from 'node:fs'
import { IDBFactory } from 'fake-indexeddb'
import { beforeAll, expect, it, vi } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { emptyDirectDocument, parseDirectDocument, serializeDirectDocument } from '../src/app/directModeling'
import { prepareSolidStepImport } from '../src/kernel/solidStepExchange'
import { transformSolidInstance } from '../src/kernel/solidInstances'
import { checkSolidClearance } from '../src/kernel/geometry/brep/clearance'
import { isolateWithin, isolatedInView, readIsolation } from '../src/app/isolationStack'
import { evaluatePinnedMeasurement, pinClearanceMeasurement } from '../src/app/pinnedMeasurements'

const M5 = readFileSync(new URL('./fixtures/m5-shared-assembly-ap214.step', import.meta.url), 'utf8')
const EXPECTED_PLATE_VOL = 48000 - 12 * Math.PI * 25

beforeAll(async () => {
  vi.stubGlobal('indexedDB', new IDBFactory())
  await warmGeometryKernel()
})

it('moves and isolates one M5 occurrence while keeping the pinned clearance, units and reload consistent', async () => {
  const imported = await prepareSolidStepImport(M5, emptyDirectDocument())
  const [source, instance] = imported.document.bodies
  expect(source).toBeDefined()
  expect(instance).toBeDefined()

  const pinned = pinClearanceMeasurement(imported.document, source!.id, instance!.id, 'M5 gap')
  let doc = pinned.document
  const measurement = pinned.measurement
  const initial = evaluatePinnedMeasurement(doc, measurement)
  expect(initial.status).toBe('ok')
  expect(initial.gapMm).toBeCloseTo(20, 4)
  expect(initial.boundsA!.min[0]).toBeCloseTo(0, 6)
  expect(initial.boundsA!.max[0]).toBeCloseTo(80, 6)
  expect(initial.boundsB!.min[0]).toBeCloseTo(100, 6)
  expect(initial.boundsB!.max[0]).toBeCloseTo(180, 6)
  expect(initial.totalVolumeMm3).toBeCloseTo(2 * EXPECTED_PLATE_VOL, 3)

  // Isolate only the second occurrence.
  const isolation = isolateWithin([], [instance!.id])
  expect(isolatedInView(isolation, instance!.id)).toBe(true)
  expect(isolatedInView(isolation, source!.id)).toBe(false)

  // Move only the second occurrence by +5 mm along X.
  doc = transformSolidInstance(doc, instance!.id, [5, 0, 0], [0, 0, 1], 0, 1)
  const movedSource = doc.bodies.find(b => b.id === source!.id)!
  const movedInstance = doc.bodies.find(b => b.id === instance!.id)!
  const afterMove = evaluatePinnedMeasurement(doc, measurement)
  expect(afterMove.status).toBe('ok')
  expect(afterMove.gapMm).toBeCloseTo(25, 4)
  expect(afterMove.boundsA!.min[0]).toBeCloseTo(0, 6)
  expect(afterMove.boundsA!.max[0]).toBeCloseTo(80, 6)
  expect(afterMove.boundsB!.min[0]).toBeCloseTo(105, 6)
  expect(afterMove.boundsB!.max[0]).toBeCloseTo(185, 6)
  expect(afterMove.totalVolumeMm3).toBeCloseTo(initial.totalVolumeMm3!, 3)

  // Verify certified B-rep clearance matches the updated 25 mm gap.
  expect(checkSolidClearance(movedSource.brep!, movedInstance.brep!, 24.99).status).toBe('clear')
  expect(checkSolidClearance(movedSource.brep!, movedInstance.brep!, 25.01).status).not.toBe('clear')

  // Switch document units mm -> cm -> in; gapMm and coordinates stay invariant.
  doc = { ...doc, units: 'cm' }
  const inCm = evaluatePinnedMeasurement(doc, measurement)
  expect(inCm.gapMm).toBeCloseTo(25, 4)
  expect(inCm.displayGap).toContain('2.5')
  expect(inCm.displayGap).toContain('cm')

  doc = { ...doc, units: 'in' }
  const inInches = evaluatePinnedMeasurement(doc, measurement)
  expect(inInches.gapMm).toBeCloseTo(25, 4)
  expect(inInches.displayGap).toContain('in')

  // Serialize and reload both document and isolation stack.
  const reloaded = parseDirectDocument(serializeDirectDocument(doc))
  const reloadedIsolation = readIsolation(JSON.parse(JSON.stringify(isolation)), id =>
    reloaded.bodies.some(b => b.id === id),
  )
  expect(reloaded.units).toBe('in')
  expect(reloaded.pinnedMeasurements).toHaveLength(1)
  expect(isolatedInView(reloadedIsolation, instance!.id)).toBe(true)
  expect(isolatedInView(reloadedIsolation, source!.id)).toBe(false)

  const afterReload = evaluatePinnedMeasurement(reloaded, reloaded.pinnedMeasurements![0]!)
  expect(afterReload.status).toBe('ok')
  expect(afterReload.gapMm).toBeCloseTo(25, 4)
  expect(afterReload.boundsA!.min[0]).toBeCloseTo(0, 6)
  expect(afterReload.boundsA!.max[0]).toBeCloseTo(80, 6)
  expect(afterReload.boundsB!.min[0]).toBeCloseTo(105, 6)
  expect(afterReload.boundsB!.max[0]).toBeCloseTo(185, 6)
  expect(afterReload.totalVolumeMm3).toBeCloseTo(initial.totalVolumeMm3!, 3)
  expect(afterReload.displayGap).toBe(inInches.displayGap)
}, 180_000)
