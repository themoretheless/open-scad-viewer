import { transformBodies } from '../src/app/directSolidTools'
import { featureHistory } from '../src/kernel/geometry/brep/featureHistory'
import { sleevePreset, spinnerPreset } from '../src/features/directModeler/featurePresets'
import { exportDirectStepV9, importDirectStepV9 } from '../src/kernel/cadNurbsStep'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { mainSolidExpectation, mainSolidResult, type MainSolidResponse } from '../src/kernel/mainSolidProtocol'
import { createMainSolidWorkerHandler } from '../src/kernel/mainSolidWorkerRuntime'
import { retainedFeatureInWorker } from '../src/kernel/retainedCadClient'
import { type RetainedFeaturePreview } from '../src/kernel/retainedFeature'
import { DirectHistory, parseDirectDocument, serializeDirectDocument } from '../src/app/directModeling'
import { isFeatureHistory, reviseFeature, type RidgeHistory } from '../src/app/directFeatureHistory'
import { retainedFaceBinding } from '../src/features/directModeler/useRetainedFaceSelection'
import { ridgeStock } from './helpers/cadKernelFixtures'

beforeAll(async () => {
  await warmGeometryKernel()
})
function first(): RidgeHistory {
  return {
    kind: 'ridge',
    stock: structuredClone(ridgeStock) as RidgeHistory['stock'],
    cursor: 0,
    format: 'brep-feature/1',
    revisions: [{ radiiMm: [7, 1, 8, 0.75], transitionMm: [3, 8], trimToWalls: true }],
  }
}

it('preserves the immutable revision across the worker boundary and verifies source, report, mesh and ownership', async () => {
  const history = first()
  const job = { kind: 'retainedFeature' as const, request: { history } }
  const result: MainSolidResponse[] = []
  const execute = createMainSolidWorkerHandler(r => result.push(r))
  const expected = mainSolidExpectation(job)
  await execute({ version: 1, id: 1, job })
  const r = result[0]!
  if (!r.ok) throw Error(JSON.stringify(r.error))
  const preview = r.result as RetainedFeaturePreview
  expect(mainSolidResult(expected, preview)).toBe(true)
  if (preview.kind !== 'ridge') throw Error('Expected a corner')
  const valid = (edit: object) => mainSolidResult(expected, { ...preview, ...edit })
  expect(valid({ targetId: 'unrelated' })).toBe(false)
  expect(valid({ lines: preview.lines.slice(1) })).toBe(false)
  expect(valid({ mesh: { ...preview.mesh, topologyFaceIds: preview.mesh.topologyFaceIds!.slice(1) } })).toBe(false)
  expect(valid({ report: { ...preview.report, arms: preview.report.arms.slice().reverse() } })).toBe(false)
  expect(valid({ report: { ...preview.report, maxHessianGapPerMm: 1 } })).toBe(false)
  expect(valid({ history: { ...history, cursor: 1 } })).toBe(false)
})

it('replays from a saved document, keeps a redo cursor and refuses a stale direct edit', async () => {
  const history = first()
  const started = retainedFeatureInWorker({ history })
  history.revisions[0]!.radiiMm[0] = 2
  const built = await started
  expect(built.history).toEqual(first())
  const body = { id: 't', name: 'Top', brep: built.model, mesh: built.mesh, featureHistory: built.history }
  const text = serializeDirectDocument({ version: 1, sketches: [], bodies: [body] })
  const doc = parseDirectDocument(text)
  const stored = doc.bodies[0]!,
    previous = stored.featureHistory!
  expect(retainedFaceBinding(stored)).not.toBeNull()
  const target = { id: stored.id, model: stored.brep!, previous }
  const edited = reviseFeature(previous, history.revisions[0]!)
  const update = await retainedFeatureInWorker({ history: edited, target })
  expect(update.targetId).toBe(stored.id)
  expect(update.model.topologyIds!.bodies).not.toEqual(stored.brep!.topologyIds!.bodies)
  expect(update.history.cursor).toBe(1)
  expect(update.history.revisions).toHaveLength(2)
  const state = new DirectHistory(doc)
  state.commit({
    ...doc,
    bodies: [{ ...stored, brep: update.model, mesh: update.mesh, featureHistory: update.history }],
  })
  state.undo()
  expect(state.document.bodies[0]!.featureHistory).toEqual(first())
  state.redo()
  expect(state.document.bodies[0]!.featureHistory).toEqual(edited)
  const original = await retainedFeatureInWorker({
    history: { ...edited, cursor: 0 },
    target: { id: 't', model: update.model, previous: edited },
  })
  expect(original.model).toEqual(built.model)
  expect(original.history).toMatchObject({ cursor: 0, revisions: edited.revisions })
  const changed = structuredClone(target)
  changed.model.faces[0]!.surface.controlPoints[0]![0]![2]! += 0.001
  await expect(retainedFeatureInWorker({ history: edited, target: changed })).rejects.toThrow(/changed/)
  const damaged = JSON.parse(text)
  damaged.bodies[0].featureHistory.revisions[0].radiiMm.pop()
  expect(() => parseDirectDocument(JSON.stringify(damaged))).toThrow(/history/)
})

it('validates all revisions, refuses cross-operation edits, and cancels before request dispatch', async () => {
  const history = first()
  expect(() => reviseFeature(history, { boreRadiusMm: 5, ends: [{ kind: 'sharp' }, { kind: 'sharp' }] })).toThrow()
  expect(isFeatureHistory({ ...history, cursor: 1 })).toBe(false)
  expect(isFeatureHistory({ ...history, model: {} })).toBe(false)
  const v = { ...history, revisions: [history.revisions[0], {}] }
  expect(isFeatureHistory(v)).toBe(false)
  const abort = new AbortController()
  abort.abort()
  await expect(retainedFeatureInWorker({ history }, abort.signal)).rejects.toMatchObject({ name: 'AbortError' })
})

it.each([
  ['sleeve', sleevePreset],
  ['spinner', spinnerPreset],
] as const)(
  'reopens the %s with the original edge and face identities and independent end dimensions',
  async (caseName, preset) => {
    const history = preset()
    const expected = mainSolidExpectation({ kind: 'retainedFeature', request: { history } })
    const preview = await retainedFeatureInWorker({ history })
    if (preview.kind !== 'bore') throw Error('Expected a bore')
    const { model, mesh, report } = preview
    expect(mainSolidResult(expected, preview)).toBe(true)
    expect(mainSolidResult(expected, { ...preview, report: { ...report, wallFaces: [] } })).toBe(false)
    expect(mainSolidResult(expected, { ...preview, report: { ...report, channelVolumeMm3: 1 } })).toBe(false)
    expect(report.resultShells).toBe(caseName === 'spinner' ? 2 : 1)
    expect(mesh.report.closed).toBe(true)
    const r = mesh.edgeSampling!
    expect(r.edgeIds).toEqual(model.topologyIds!.edges)
    expect(r.maximumErrorMm).toBeLessThanOrEqual(r.requestedToleranceMm)
    expect(r.requestedToleranceMm).toBeLessThanOrEqual(report.radialClearanceLowerMm / 6)
    expect(r.interiorCertified).toBe(false)
    for (const changed of [
      undefined,
      { ...r, divisions: r.divisions.map(x => x + 1) },
      { ...r, maximumErrorMm: 1 },
      { ...r, interiorCertified: true },
      { ...r, edgeIds: [...r.edgeIds].reverse() },
    ]) {
      expect(mainSolidResult(expected, { ...preview, mesh: { ...mesh, edgeSampling: changed } })).toBe(false)
    }
    const stale = structuredClone(preview.lines)
    stale[0]![0]![2] += 1e-4
    expect(mainSolidResult(expected, { ...preview, lines: stale })).toBe(false)
    if (caseName === 'spinner') {
      expect(r.requestedToleranceMm).toBe(0.008)
      expect(Math.abs(mesh.report.signedVolumeMm3 - 2665.65554257964)).toBeLessThan(26.66)
    }
    expect(new Set(mesh.topologyFaceIds)).toEqual(new Set(model.topologyIds!.faces))
    const body = { id: 'part', name: caseName, brep: model, mesh, featureHistory: history }
    const copy = parseDirectDocument(serializeDirectDocument({ version: 1, sketches: [], bodies: [body] })).bodies[0]!
    expect(copy.featureHistory).toEqual(history)
    expect(retainedFaceBinding(copy)).not.toBeNull()
    const imported = importDirectStepV9(exportDirectStepV9(copy.brep!, 'cm').text).model
    for (const k of ['faces', 'edges', 'vertices', 'loops', 'shells', 'bodies'] as const)
      expect(new Set(imported.topologyIds![k])).toEqual(new Set(model.topologyIds![k]))
    expect(imported.bodies[0]!.innerShells).toHaveLength(report.resultShells - 1)
  },
)

it('replays local dimensions after scaling, verifies hidden revisions and rejects a substituted frame', async () => {
  const h = sleevePreset()
  const created = featureHistory({ action: 'create', kind: 'bore', stock: h.stock, plan: h.revisions[0]! })
  const plan = {
    ...h.revisions[0]!,
    ends: [{ kind: 'sharp' as const }, h.revisions[0]!.ends[1]] as (typeof h.revisions)[number]['ends'],
  }
  const edited = featureHistory({ action: 'revise', document: created.document, current: created.model, plan })
  const before = featureHistory({ action: 'undo', document: edited.document, current: edited.model })
  const front = await retainedFeatureInWorker({ history: before.document })
  const [b] = transformBodies(
    [{ id: 's', name: 'sleeve', mesh: front.mesh, brep: front.model, featureHistory: before.document }],
    [5, -3, 1],
    [0, 0, 1],
    90,
    0.5,
  )
  const stored = parseDirectDocument(serializeDirectDocument({ version: 1, sketches: [], bodies: [b!] })).bodies[0]!
  const previous = stored.featureHistory!,
    target = { id: 's', model: stored.brep!, previous }
  expect(previous.placement).toBeDefined()
  const history = { ...previous, cursor: 1 }
  const replay = await retainedFeatureInWorker({ history, target })
  expect(replay.report).toEqual(edited.report)
  expect(replay.model).toEqual(featureHistory({ action: 'redo', document: previous, current: stored.brep! }).model)
  expect(replay.model.topologyIds).toEqual(edited.model.topologyIds)
  expect(replay.mesh.report.closed).toBe(true)
  const forged = structuredClone(history)
  forged.placement![0]![3]! += 1
  await expect(retainedFeatureInWorker({ history: forged, target })).rejects.toThrow(/stock/)
  forged.placement![1] = forged.placement![0]!
  expect(isFeatureHistory(forged)).toBe(false)
  const invalid = structuredClone(previous)
  if (invalid.kind !== 'bore') throw Error('Expected bore')
  invalid.revisions[1]!.boreRadiusMm = 14
  await expect(retainedFeatureInWorker({ history: invalid })).rejects.toThrow()
})
