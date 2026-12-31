import { readFileSync } from 'node:fs'
import { beforeAll, beforeEach, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { exportDirectStepLod0, importDirectStepV9 } from '../src/kernel/cadNurbsStep'
import { importStepForWorkbench } from '../src/kernel/cadStepRouting'
import { exportSolidStepCurrent } from '../src/kernel/solidStepExchange'
import { stepLod0Cache } from '../src/exchange/stepLod0Cache'
import { createStepLod0BenchmarkFixture } from '../benchmarks/step-lod0-fixture'
import { parseDirectDocument } from '../src/app/directModeling'
import { stringifyMeshJson } from '../src/exchange/meshJson'

const replicas = readFileSync('crates/cad-step/tests/fixtures/tessellated-ap242.step', 'utf8')
const sheet = readFileSync('crates/cad-step/tests/fixtures/bounded-surface-ap242.step', 'utf8')
beforeAll(async () => {
  await warmGeometryKernel()
})
beforeEach(() => stepLod0Cache.clear())

function roundtrip(text: string) {
  const result = importStepForWorkbench(text)
  const doc = parseDirectDocument(
    stringifyMeshJson({ version: 1, sketches: [], bodies: result.bodies, interchange: { step: result.report } }),
  )
  expect(doc.bodies).toHaveLength(result.bodies.length)
  return { result, doc }
}

it('opens shared-coordinate sets and shells with per-index normals as independent display bodies', () => {
  const { result, doc } = roundtrip(replicas)
  expect(result.report).toMatchObject({
    route: 'tessellated-shape',
    retained: false,
    lod0CacheKey: result.lod0!.cacheKey,
  })
  expect(result.bodies.map(b => b.name)).toEqual(['corner', 'fan', 'crease', 'tetra'])
  expect(result.bodies.every(b => !b.brep)).toBe(true)
  expect(result.tessellatedPresentation!.map(p => p.normals.length)).toEqual([21, 0, 18, 0])
  expect(result.tessellatedPresentation![0]!.normals).toEqual([
    ...Array(4).fill([0, 0, 1]).flat(),
    ...Array(3).fill([0, -1, 0]).flat(),
  ])
  expect(result.tessellatedPresentation![1]!.primitive).toBe('strips-and-fans')
  expect(doc.interchange!.step!.lod0ShellCacheKeys).toHaveLength(4)
  const first = result.bodies[0]!
  expect(Math.max(...first.mesh.positions)).toBe(10)
  expect([...first.mesh.indices]).toEqual([0, 1, 2, 2, 1, 3, 4, 6, 5])
  first.mesh.positions.fill(999)
  const again = importStepForWorkbench(replicas)
  expect(Math.max(...again.bodies[0]!.mesh.positions)).toBe(10)
  for (const [i, id] of [4, 5, 6, 8].entries()) {
    const step = exportDirectStepLod0(replicas, id)
    const copy = importStepForWorkbench(step.text)
    expect(copy.bodies).toHaveLength(1)
    expect(copy.bodies[0]!.mesh).toEqual(again.bodies[i]!.mesh)
    expect(copy.tessellatedPresentation![0]!.normals).toEqual(again.tessellatedPresentation![i]!.normals)
  }
})

it('persists a bounded sheet with an actual hole and exports it without claiming a solid', async () => {
  const { result, doc } = roundtrip(sheet)
  expect(result.report).toMatchObject({ route: 'retained-ap242-brep', retained: true })
  const body = doc.bodies[0]!
  expect(body.brep!.bodies).toHaveLength(0)
  expect(body.brep!.faces[0]!.holes).toHaveLength(1)
  expect(body.brep!.shells[0]!.closed).toBe(false)
  const step = await exportSolidStepCurrent(body, 'cm')
  const again = importDirectStepV9(step)
  expect(again.model.topologyIds).toEqual(body.brep!.topologyIds)
  expect(again.model.faces[0]!.holes).toHaveLength(1)
})

it('keeps an unlinked or displaced replica out of an exact part', () => {
  const original = createStepLod0BenchmarkFixture()
  const correct = roundtrip(original.mixedText).result
  expect(correct.lod0).toBeDefined()
  const displaced = createStepLod0BenchmarkFixture(0.125).mixedText
  const unrelated = original.mixedText.replace(/#\d+=GEOMETRIC_MODEL_RELATIONSHIP\([^;]*;/, '')
  for (const text of [unrelated, displaced]) {
    const { result } = roundtrip(text)
    expect(result.report.retained).toBe(true)
    expect(result.lod0).toBeUndefined()
    expect(result.report.metadataLoss.join(' ')).toContain('exact B-rep was tessellated')
    expect([...result.bodies[0]!.mesh.positions]).toEqual(original.exactMesh.positions)
  }
})

it('refuses a corrupt standard index without caching a partial document', () => {
  const broken = replicas.replace('(4,1,3,2)', '(4,1,3,0)')
  expect(() => importStepForWorkbench(broken)).toThrow()
  expect(stepLod0Cache.stats().entries).toBe(0)
})

it('keeps AP242 annotations with the original STEP graph without upgrading conformance', async () => {
  const { stepPmi } = await import('../src/kernel/cadStepPmi')
  const { exportRetainedStepForWorkbench } = await import('../src/kernel/cadStepRouting')
  const text = readFileSync('crates/cad-step/tests/fixtures/curved-bracket-ap242.step', 'utf8')
  const ids = stepPmi({ action: 'read', text }).report.faceIds
  const added = stepPmi({
    action: 'annotate',
    text,
    tolerances: [
      {
        faceId: ids[7]!,
        name: 'Test',
        kind: 'PARALLELISM_TOLERANCE',
        magnitudeMm: 0.05,
        datums: [{ faceId: ids[6]!, label: 'A' }],
      },
    ],
  })
  const { result } = roundtrip(added.text!)
  expect(result.pmi).toEqual(added.report)
  expect(result.retainedDocument!.graphIdentity).toBe(added.report.graphIdentity)
  expect(added.report.pmi!.tolerances[0]!.datumReferences[0]!.datums[0]!.faceId).toBe(ids[6])
  expect(exportRetainedStepForWorkbench(result.retainedModel!, result.retainedDocument).text).toBe(added.text)
  // One item that names no face is left out and named, the rest is kept.
  const bad = added.text!.replace('#10,#499)', '#10,#10)')
  const reopened = importStepForWorkbench(bad)
  const kept = reopened.pmi!.pmi!
  expect(reopened.pmi!.error).toBeNull()
  expect(kept.tolerances.length + kept.datumFeatures.length).toBeLessThan(2)
  expect(kept.diagnostics.some(d => d.kind === 'Skipped')).toBe(true)
  expect(reopened.retainedModel).toEqual(result.retainedModel)
  expect(reopened.report.semanticConformance).toEqual(result.report.semanticConformance)
}, 60000)

it('writes a size whose nominal value is measured on the body', async () => {
  const { stepPmi } = await import('../src/kernel/cadStepPmi')
  const text = readFileSync('crates/cad-step/tests/fixtures/curved-bracket-ap242.step', 'utf8')
  const ids = stepPmi({ action: 'read', text }).report.faceIds
  const size = {
    kind: 'distance' as const,
    faceId: ids[6]!,
    toFaceId: ids[7]!,
    deviations: [-0.1, 0.25] as [number, number],
  }
  const added = stepPmi({ action: 'dimension', text, dimensions: [size] })
  const [row] = stepPmi({ action: 'read', text: added.text! }).report.pmi!.dimensions!
  expect(row).toMatchObject({
    nominal: 26,
    lower: 25.9,
    upper: 26.25,
    unit: 'mm',
    faceIds: [ids[6]],
    toFaceIds: [ids[7]],
  })
  expect(() => stepPmi({ action: 'dimension', text, dimensions: [{ ...size, toFaceId: ids[6]! }] })).toThrow()
  expect(() =>
    stepPmi({ action: 'dimension', text, dimensions: [{ ...size, kind: 'diameter', toFaceId: null }] }),
  ).toThrow()
})

it('matches PMI worker replies to the request and uses the tessellator face IDs for the projection', async () => {
  const { stepPmiInWorker } = await import('../src/kernel/retainedCadClient')
  const { pmiDrawing, suggestStepLayouts } = await import('../src/kernel/stepPmiDrawing')
  const { mainSolidResult, mainSolidExpectation } = await import('../src/kernel/mainSolidProtocol')
  const text = readFileSync('crates/cad-step/tests/fixtures/curved-bracket-ap242.step', 'utf8')
  const read = { action: 'read' as const, text }
  const check = (request: import('../src/kernel/cadStepPmi').StepPmiRequest, result: unknown) =>
    mainSolidResult(mainSolidExpectation({ kind: 'stepPmi', request }), result)
  const source = await stepPmiInWorker(read)
  expect(check(read, source)).toBe(true)
  const mesh = source.mesh!
  expect(new Set(mesh.owners)).toEqual(new Set([0, 1, 2, 3, 4, 5, 6, 7]))
  expect(check(read, { ...source, mesh: { ...mesh, owners: mesh.owners.map(() => -1) } })).toBe(false)
  const ids = source.report.faceIds
  const command = {
    action: 'annotate' as const,
    text,
    tolerances: [
      {
        faceId: ids[7]!,
        kind: 'PARALLELISM_TOLERANCE' as const,
        name: 'parallel',
        magnitudeMm: 0.1,
        datums: [{ label: 'A', faceId: ids[6]! }],
      },
    ],
  }
  const next = await stepPmiInWorker(command)
  expect(check(command, next)).toBe(true)
  expect(check(read, next)).toBe(false)
  expect(check(command, { ...next, text: next.text!.replace('AP242', 'AP214') })).toBe(false)
  const bad = structuredClone(next)
  bad.report.pmi!.tolerances[0]!.faceId = ids[0]!
  expect(check(command, bad)).toBe(false)
  const layouts = suggestStepLayouts(next.report, mesh, 1)
  expect(layouts.map(l => l.anchorMm[2])).toEqual([26, 0])
  expect(layouts[0]!.frameOriginMm[1]).toBeLessThan(layouts[1]!.frameOriginMm[1])
  const place = { action: 'presentation' as const, text: next.text!, layouts, heightMm: 1 }
  const framed = await stepPmiInWorker(place)
  expect(check(place, framed)).toBe(true)
  const first = framed.report.pmi!.presentationPolylines[0]!
  first.points[0]![1] = NaN
  expect(check(place, framed)).toBe(false)
  const reopened = await stepPmiInWorker({ action: 'read', text: framed.text! })
  for (const view of ['iso', 'xy', 'xz', 'yz'] as const) {
    const drawing = pmiDrawing(reopened.report, reopened.mesh, view, true)!
    expect(drawing.box.split(' ').map(Number).every(Number.isFinite)).toBe(true)
    expect(drawing.lines.length).toBeGreaterThan(4)
    expect(drawing.areas.length).toBe(mesh.owners.length)
    expect(pmiDrawing(reopened.report, reopened.mesh, view, false)?.lines).toHaveLength(0)
  }
  const abort = new AbortController()
  const running = stepPmiInWorker(read, abort.signal)
  abort.abort()
  await expect(running).rejects.toMatchObject({ name: 'AbortError' })
}, 60000)
