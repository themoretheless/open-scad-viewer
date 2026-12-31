import { transformSelection, shellSolid } from '../src/app/directSolidTools'
import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { mainSolidExpectation, mainSolidResult, type MainSolidResponse } from '../src/kernel/mainSolidProtocol'
import { createMainSolidWorkerHandler } from '../src/kernel/mainSolidWorkerRuntime'
import { directEditInWorker } from '../src/kernel/retainedCadClient'
import type { DirectEditRequest, DirectEditPreview, EditCommand } from '../src/kernel/directEditPreview'
import {
  analyzeNurbsBrep,
  directHistory,
  editBrepDirect,
  type NurbsBrep,
  type DirectOperation,
  type DirectState,
} from '../src/kernel/geometry/brep'
import { isDirectJournal, journalSteps } from '../src/app/directJournal'
import { parseDirectDocument, serializeDirectDocument, DirectHistory } from '../src/app/directModeling'
import {
  setThreadForm,
  stockOptions,
  threadHole,
  initialEdit,
  selectedLines,
  canEdit,
} from '../src/features/directModeler/directEditForm'
import { retainedFaceBinding, retainedFaceIndices } from '../src/features/directModeler/useRetainedFaceSelection'
import { exportDirectStepV9, importDirectStepV9 } from '../src/kernel/cadNurbsStep'
import { directBrepDigest } from '../src/core/directBrepDigest'

beforeAll(async () => {
  await warmGeometryKernel()
})

function valid(req: DirectEditRequest, p: DirectEditPreview) {
  const expected = mainSolidExpectation({ kind: 'directHistory', request: req })
  expect(mainSolidResult(expected, p), JSON.stringify(req.action === 'edit' ? req.command : req.action)).toBe(true)
  return (delta: object) => mainSolidResult(expected, { ...p, ...delta })
}

async function execute(request: DirectEditRequest) {
  const result: MainSolidResponse[] = []
  const run = createMainSolidWorkerHandler(r => result.push(r))
  await run({ version: 1, id: 1, job: { kind: 'directHistory', request } })
  const r = result[0]!
  if (!r.ok) throw Error(JSON.stringify(r.error))
  const p = r.result as DirectEditPreview
  valid(request, p)
  return p
}

function change(s: DirectState, command: EditCommand): DirectEditRequest {
  return { action: 'edit', id: 'body', model: s.model, journal: s.document, command }
}
const append = (id: string, edit: DirectOperation): EditCommand => ({
  action: 'commit',
  change: { type: 'append', id, edit },
})

it('checks the SHA chain, topology, mesh, active body and undo prefix at the worker boundary', async () => {
  const root = await execute({ action: 'create', stock: { ...stockOptions.torus, axis: [0, 0.6, 0.8] } })
  const next = change(root, append('shift', { kind: 'move', scope: 'carrier', face: 2, vectorMm: [3, 2, 4] }))
  const pending = directEditInWorker(next)
  const shifted = await pending
  const check = valid(next, shifted)
  expect(check({ targetId: 'wrong' })).toBe(false)
  expect(check({ prior: null })).toBe(false)
  expect(check({ model: root.model })).toBe(false)
  expect(check({ resultHash: root.resultHash })).toBe(false)
  expect(check({ steps: [] })).toBe(false)
  const report = shifted.steps[0]!.report!
  const forged = { ...shifted.steps[0]!, report: { ...report, supportErrorMm: 1 } }
  expect(check({ steps: [forged] })).toBe(false)
  const lines = structuredClone(shifted.lines)
  lines[0]![0]![0] += 0.25
  expect(check({ lines })).toBe(false)
  const mesh = { ...shifted.mesh, topologyFaceIds: shifted.mesh.topologyFaceIds!.slice(1) }
  expect(check({ mesh })).toBe(false)
  const other = structuredClone(shifted.model)
  other.faces[0]!.surface.controlPoints[0]![0]![1]! += 0.01
  expect(check({ model: other })).toBe(false)
  const edited = await execute(
    change(shifted, append('size', { kind: 'offset', scope: 'carrier', face: 0, distanceMm: 0.5 })),
  )
  expect(edited.steps[1]!.edit).toMatchObject({ face: root.model.topologyIds!.faces[0] })
  const undo = await execute(change(edited, { action: 'undo' }))
  expect(undo.model).toEqual(shifted.model)
  expect(undo.document.events.length).toBe(2)
  const invalid = structuredClone(undo.document)
  invalid.events[1]!.change.id = 'corrupt'
  expect(isDirectJournal(invalid)).toBe(false)
  await expect(directEditInWorker({ action: 'open', journal: invalid })).rejects.toMatchObject({
    code: 'BREP_DIRECT_HISTORY_INVALID',
  })
  await expect(
    directEditInWorker({ ...change(undo, { action: 'redo' }), model: root.model } as DirectEditRequest),
  ).rejects.toMatchObject({ code: 'BREP_DIRECT_HISTORY_STALE' })
  const redo = await execute(change(undo, { action: 'redo' }))
  expect(redo.resultHash).toBe(edited.resultHash)
  const reordered = await execute(change(redo, { action: 'commit', change: { type: 'reorder', id: 'size', index: 0 } }))
  const suppressed = await execute(
    change(reordered, { action: 'commit', change: { type: 'suppress', id: 'shift', suppressed: true } }),
  )
  expect(suppressed.steps[1]!.report).toBeNull()
  const revised = await execute(
    change(suppressed, {
      action: 'commit',
      change: {
        type: 'revise',
        id: 'size',
        edit: { kind: 'offset', scope: 'carrier', distanceMm: 1, face: root.model.topologyIds!.faces[0]! },
      },
    }),
  )
  expect(revised.steps[0]!.report?.volumeAfterMm3).toBeCloseTo(2 * Math.PI ** 2 * 12 * 4 ** 2, 7)
  const simple = await execute(change(revised, { action: 'commit', change: { type: 'remove', id: 'shift' } }))
  const first = await execute(change(simple, { action: 'checkout', cursor: 0 }))
  expect(first.resultHash).toBe(root.resultHash)
})

it('resolves selections from triangle ownership and enforces inferred dependencies after feature recognition', async () => {
  const root = await execute({ action: 'create', stock: stockOptions.block })
  const fillet = initialEdit('fillet', root.model, 0)
  const request: DirectEditRequest = { action: 'edit', id: 'body', model: root.model, command: append('round', fillet) }
  const a = await execute(request)
  const scan = await execute(change(a, { action: 'recognize' }))
  const fit = scan.analysis!.features!.find(f => f.kind === 'fillet')!
  expect(fit.size.radiusMinMm).toBeCloseTo(1)
  expect(selectedLines(scan, fit.faces).length).toBeGreaterThan(0)
  const binding = retainedFaceBinding({ id: 'a', name: 'A', mesh: a.mesh, brep: a.model })
  expect(retainedFaceIndices(binding, [[a.mesh.topologyFaceIds!.indexOf(fit.faceIds[0]!)]])).toEqual([fit.faces[0]])
  const bad = structuredClone(scan.analysis)!
  bad.features![0]!.faceIds[0] = 'f:' + '1'.repeat(32)
  expect(valid(change(a, { action: 'recognize' }), scan)({ analysis: bad })).toBe(false)
  const estimate = await execute(change(a, { action: 'estimate', fillets: true, holes: false, pockets: false }))
  expect(estimate.analysis?.removedFeatures).toHaveLength(1)
  expect(estimate.model).toEqual(a.model)
  const removed = await execute(change(a, append('sharp', { kind: 'remove', feature: fit.kind, faceIds: fit.faceIds })))
  expect(removed.steps[1]!.dependsOn).toEqual(['round'])
  expect(removed.steps[1]!.allowed).toEqual([1, 1])
  expect(removed.steps[1]!.report?.volumeAfterMm3).toBeCloseTo(24000, 6)
  const dropped = await execute(
    change(removed, { action: 'commit', change: { type: 'suppress', id: 'round', suppressed: true } }),
  )
  expect(dropped.steps[1]!.dangling).toBe(true)
  expect(dropped.model).toEqual(root.model)
  expect(journalSteps(dropped.document)[1]?.dangling).toBe(true)
  await expect(
    directEditInWorker(change(removed, { action: 'commit', change: { type: 'reorder', id: 'sharp', index: 0 } })),
  ).rejects.toMatchObject({ code: 'BREP_FEATURE_REORDER_CONFLICT' })
  expect(() => editBrepDirect(removed.model, { kind: 'remove', feature: fit.kind, faceIds: fit.faceIds })).toThrow()
})

it('keeps both wall identities through JSON, CAD history, STEP and a fresh edit', async () => {
  const root = await execute({ action: 'create', stock: stockOptions.tube })
  const next = await execute(
    change(root, append('wall', { kind: 'replace', face: 5, target: { kind: 'tube', outerMm: 12, innerMm: 7 } })),
  )
  const body = { id: 's', name: 'Sleeve', brep: next.model, mesh: next.mesh, directJournal: next.document }
  const saved = serializeDirectDocument({ version: 1, sketches: [], bodies: [body] })
  const restored = parseDirectDocument(saved)
  const original = restored.bodies[0]!
  expect(canEdit(original)).toBe(true)
  const reopened = await execute({ action: 'open', journal: original.directJournal! })
  expect(reopened.model).toEqual(next.model)
  const future = await execute(
    change(reopened, append('shrink', { kind: 'offset', scope: 'carrier', face: 5, distanceMm: 0.25 })),
  )
  const state = new DirectHistory(restored)
  state.commit({
    ...restored,
    bodies: [{ ...original, mesh: future.mesh, brep: future.model, directJournal: future.document }],
  })
  state.undo()
  expect(state.document.bodies[0]?.directJournal).toEqual(next.document)
  state.redo()
  expect(state.document.bodies[0]?.directJournal).toEqual(future.document)
  const changed = JSON.parse(saved)
  changed.bodies[0].directJournal.events[0].change.edit.target.outerMm = 19
  expect(() => parseDirectDocument(JSON.stringify(changed))).toThrow(/journal/)
  const copy = importDirectStepV9(exportDirectStepV9(next.model, 'cm').text)
  expect(copy.model.topologyIds!.faces).toEqual(next.model.topologyIds!.faces)
  const fresh = await execute({
    action: 'edit',
    model: copy.model,
    id: 'imported',
    command: append('touch', {
      kind: 'offset',
      scope: 'carrier',
      face: body.brep.topologyIds!.faces[5]!,
      distanceMm: 0.5,
    }),
  })
  expect(fresh.steps[0]!.report?.volumeAfterMm3).toBeCloseTo(12 * Math.PI * (144 - 6.5 ** 2), 6)
})

it('compares digests by value and refuses stale input and pre-cancelled requests', async () => {
  const stock = structuredClone(stockOptions.sphere)
  const source = directHistory({ action: 'create', model: stock })
  expect(directBrepDigest('body', source.model, '')).toBe(source.resultHash)
  expect(directBrepDigest('test', { b: [-0, 1], a: true }, '')).toBe(
    directBrepDigest('test', { a: true, b: [0, 1] }, ''),
  )
  const input: DirectEditRequest = { action: 'create', stock }
  const p = directEditInWorker(input)
  stock.radius = 14
  const result = await p
  expect(result.resultHash).toBe(source.resultHash)
  const c = new AbortController()
  c.abort()
  await expect(directEditInWorker(input, c.signal)).rejects.toMatchObject({ name: 'AbortError' })
})

it('uses the inserted vertex as a stable feature input and rebuilds the mesh after Euler edits', async () => {
  const root = await execute({ action: 'create', stock: stockOptions.block })
  const m = root.model
  const wire = m.loops[m.faces[0]!.outer]!.coedges
  const begin = await execute(
    change(root, append('start', { kind: 'split-edge', edge: wire[0]!.edge, parameter: 0.4 })),
  )
  const finish = await execute(
    change(begin, append('finish', { kind: 'split-edge', edge: wire[2]!.edge, parameter: 0.6 })),
  )
  const cut = await execute(change(finish, append('section', { kind: 'split-face', face: 0, vertices: [8, 9] })))
  expect(cut.steps[2]?.dependsOn).toEqual(['finish', 'start'])
  expect(cut.steps[2]?.edit).toMatchObject({ vertices: finish.model.topologyIds!.vertices.slice(8) })
  const united = await execute(change(cut, append('join', { kind: 'join-faces', edge: cut.steps[2]!.report!.edgeId! })))
  expect(united.model.faces).toHaveLength(6)
  const back = await execute(change(united, append('erase', { kind: 'join-edges', edge: 12, vertex: 8 })))
  expect(back.model.vertices).toHaveLength(9)
  const restored = await execute({ action: 'open', journal: back.document })
  expect(restored.resultHash).toBe(back.resultHash)
  const bad = structuredClone(back.document)
  const entry = bad.events[2]!.change
  if (entry.type === 'append' && entry.edit.kind === 'split-face') entry.edit.vertices[0] = entry.edit.face
  expect(isDirectJournal(bad)).toBe(false)
}, 180000)

it('checks simultaneous Bernstein edge law references, contact ownership, and replay before display', async () => {
  const root = await execute({ action: 'create', stock: { kind: 'block', min: [0, 0, 0], max: [10, 8, 6] } })
  const edit: DirectOperation = {
    kind: 'blend',
    edges: [
      { kind: 'round', edge: 8, radiiMm: [0.8, 1.2, 0.7] },
      { kind: 'g2', edge: 9, face: 5, firstMm: [1.1, 0.9], otherMm: [1.4, 1.3] },
      { kind: 'g3', edge: 10, face: 3, firstMm: [1.2], otherMm: [2.1, 1.6] },
      { kind: 'chamfer', edge: 11, face: 4, firstMm: [1, 1.1], otherMm: [1.8, 0.8] },
    ],
  }
  const req = change(root, append('sides', edit))
  const state = await execute(req)
  const check = valid(req, state)
  const first = state.steps[0]!
  expect(first.edit).toMatchObject({
    kind: 'blend',
    edges: edit.edges.map(x => ({
      kind: x.kind,
      edge: root.model.topologyIds!.edges[Number(x.edge)],
      ...(x.kind === 'round' ? {} : { face: root.model.topologyIds!.faces[Number(x.face)] }),
    })),
  })
  expect(state.model.faces).toHaveLength(10)
  const rows = first.report!.rails!
  expect(rows).toHaveLength(4)
  for (const delta of [
    { removedMm3: -1 },
    { degree: 1 },
    { rails: [] },
    { rails: [{ ...rows[0], contacts: rows[1]!.contacts }, ...rows.slice(1)] },
    { rails: [{ ...rows[0], continuity: 8 }, ...rows.slice(1)] },
  ])
    expect(check({ steps: [{ ...first, report: { ...first.report, ...delta } }] })).toBe(false)
  const back = await execute(change(state, { action: 'undo' }))
  const redo = await execute(change(back, { action: 'redo' }))
  expect(redo.resultHash).toBe(state.resultHash)
  const step = exportDirectStepV9(state.model, 'cm')
  const reimport = importDirectStepV9(step.text)
  expect(reimport.model.topologyIds?.faces).toEqual(state.model.topologyIds?.faces)
})

it('keeps complete web cells as an editable B-rep and checks face ownership on preview', async () => {
  const root = await execute({ action: 'create', stock: { kind: 'block', min: [60, 2, -17], max: [76, 12, 3] } })
  const edit = {
    kind: 'lighten',
    axis: 'y',
    pattern: 'grid',
    cellMm: 9,
    ribMm: 1.2,
    rimMm: 1,
    bottomMm: 2,
    topMm: 3,
    lineWidthMm: 0.4,
    perimeters: 2,
    seed: 42,
    jitter: 0.6,
  } as const
  const req = change(root, append('grid', edit))
  const a = await execute(req)
  const check = valid(req, a)
  const first = a.steps[0]!
  expect(first.report).toMatchObject({
    through: false,
    cutCount: 4,
    closedCavities: 4,
    depthMm: 5,
    removedMm3: expect.closeTo(4 * 7.8 * 5.8 * 5, 7),
  })
  expect(a.model.bodies[0]!.innerShells).toHaveLength(4)
  expect(new Set(a.mesh.faceIds).size).toEqual(30)
  for (const diff of [
    { through: true },
    { cutCount: 5 },
    { removedMm3: 2 },
    { closedCavities: 1 },
    { capFaceIds: ['f:' + '0'.repeat(32), first.report!.capFaceIds![1]] },
  ]) {
    expect(check({ steps: [{ ...first, report: { ...first.report, ...diff } }] })).toBe(false)
  }
  const b = await execute(
    change(a, { action: 'commit', change: { type: 'revise', id: 'grid', edit: { ...edit, topMm: 0 } } }),
  )
  expect(b.model.bodies[0]!.innerShells).toHaveLength(0)
  expect(b.model.faces).toHaveLength(26)
  expect((await execute(change(b, { action: 'undo' }))).resultHash).toEqual(a.resultHash)
  const reimport = importDirectStepV9(exportDirectStepV9(a.model, 'cm').text)
  expect(reimport.model.bodies[0]!.innerShells).toHaveLength(4)
  expect(reimport.model.topologyIds?.faces).toEqual(a.model.topologyIds?.faces)
})
it('processes a mixed workbench selection as one operation and rejects stale exact data', async () => {
  const { cadOperation } = await import('../src/kernel/cadWorkbench')
  const root = await execute({ action: 'create', stock: { kind: 'block', min: [60, 2, -17], max: [76, 12, 3] } })
  const body = { id: 'block', name: 'plate', mesh: root.mesh, brep: root.model, directJournal: root.document }
  const d = { version: 1 as const, bodies: [body, { id: 'mesh', name: 'stock', mesh: root.mesh }], sketches: [] }
  const opts: import('../src/kernel/cadWorkbench').CadOptions = {
    action: 'lighten',
    ids: ['mesh', 'block'],
    sketches: [],
    axis: [0, 1, 0],
    origin: [0, 0, 0],
    amount: 0,
    count: 1,
    width: 12,
    height: 4,
    depth: 1,
    pitch: 2,
    secondary: 0,
    mode: 'grid',
    pathId: '',
    profileIds: [],
    lightening: {
      axis: 'y',
      pattern: 'grid',
      cell: 9,
      rib: 1.2,
      rim: 1,
      bottom: 0,
      top: 0,
      seed: 42,
      jitter: 0.6,
      lineWidth: 0.4,
      perimeters: 2,
    },
  }
  const next = cadOperation(d, opts)
  expect(next.bodies.map(b => b.id)).toEqual(['block', 'mesh'])
  expect(next.bodies[0]?.brep?.faces).toHaveLength(22)
  expect(isDirectJournal(next.bodies[0]!.directJournal)).toBe(true)
  expect(next.bodies[1]!.brep).toBeUndefined()
  for (const b of next.bodies) {
    expect(b.mesh.positions).toBeInstanceOf(Float64Array)
    expect(b.mesh.indices).toBeInstanceOf(Uint32Array)
  }
  expect(() => cadOperation(d, { ...opts, ids: ['block', 'absent'] })).toThrow()
  expect(() => cadOperation(d, { ...opts, ids: ['block', 'block'] })).toThrow()
  const inconsistent = { ...d, bodies: [{ ...body, directJournal: next.bodies[0]!.directJournal }, d.bodies[1]!] }
  expect(() => cadOperation(inconsistent, opts)).toThrow()
  expect(() => cadOperation(d, { ...opts, lightening: { ...opts.lightening!, pattern: 'bcc' } })).toThrow()
  expect(body.directJournal.cursor).toBe(0)
  expect(body.brep.faces).toHaveLength(6)
})

it('places every journal event, keeps redo after save and catches a swapped cached B-rep at either cursor', async () => {
  const source = await execute({ action: 'create', stock: { kind: 'block', min: [0, 0, 0], max: [10, 8, 6] } })
  const later = await execute(
    change(source, append('raise', { kind: 'offset', scope: 'strict', face: 1, distanceMm: 1 })),
  )
  const back = await execute(change(later, { action: 'undo' }))
  const body = { id: 'b', name: 'block', mesh: back.mesh, brep: back.model, directJournal: back.document }
  const original = serializeDirectDocument({ version: 1, bodies: [body], sketches: [] })
  const moved = transformSelection(parseDirectDocument(original), ['b'], [5, -8, 2], [0, 0, 1], 0, 1)
  const placed = parseDirectDocument(serializeDirectDocument(moved)).bodies[0]!
  expect(placed.directJournal?.cursor).toBe(0)
  expect(placed.directJournal?.events).toHaveLength(1)
  expect(placed.brep!.vertices[0]!.point).toEqual([5, -8, 2])
  const redo = await execute({
    action: 'edit',
    id: 'b',
    model: placed.brep!,
    journal: placed.directJournal!,
    command: { action: 'redo' },
  })
  expect(redo.model.topologyIds).toEqual(later.model.topologyIds)
  expect(redo.model.vertices[0]!.point).toEqual([5, -8, 2])
  for (const journal of [placed.directJournal, redo.document]) {
    const broken = JSON.parse(original)
    broken.bodies[0].directJournal = journal
    expect(() => parseDirectDocument(JSON.stringify(broken))).toThrow(/journal/)
  }
  expect(() => shellSolid(placed, [0], 0.25)).toThrow(/retained/)
  expect(body.brep.vertices[0]!.point).toEqual([0, 0, 0])
})

it('checks the chosen flank and control coordinates across a placed journal and its redo tail', async () => {
  const gear = { ...stockOptions.gear, teeth: 6, height: 4, bore: 0, helixAngle: -12 }
  const root = await execute({ action: 'create', stock: gear })
  const edit: DirectOperation = {
    kind: 'tooth',
    gear,
    sector: 5,
    flank: 1,
    pole: 2,
    offsetMm: [0.001, -0.0005],
    preserveTangents: true,
  }
  const req = change(root, append('flank', edit))
  const preview = await execute(req)
  const step = preview.steps[0]!,
    report = step.report!
  const accept = valid(req, preview)
  expect(report.tangentControlsPreserved).toBe(true)
  expect(preview.model.topologyIds).toEqual(root.model.topologyIds)
  expect(preview.model.vertices).toEqual(root.model.vertices)
  const other = preview.model.topologyIds!.edges[1]
  for (const patch of [
    { nominalInvoluteCertified: true },
    { bottomEdgeId: other },
    { piecesPerSector: 4 },
    { tangentControlsPreserved: false },
    { controlAfterMm: report.controlBeforeMm },
    { winding: [-1] },
    { radialRangesMm: [[4, 1]] },
    { residualBytesAfter: -1 },
  ]) {
    expect(accept({ steps: [{ ...step, report: { ...report, ...patch } }] })).toBe(false)
  }
  const placed = directHistory({
    action: 'place',
    document: preview.document,
    current: preview.model,
    matrix: [
      [0, -1, 0, 12],
      [-1, 0, 0, 7],
      [0, 0, 1, -4],
      [0, 0, 0, 1],
    ],
  })
  const opened = await execute({ action: 'open', journal: placed.document })
  const undo = await execute(change(opened, { action: 'undo' }))
  expect(undo.document.events).toHaveLength(1)
  expect((await execute(change(undo, { action: 'redo' }))).resultHash).toBe(placed.resultHash)
  const pending = structuredClone(undo.document)
  const op = pending.events[0]!.change
  if (op.type !== 'append' || op.edit.kind !== 'tooth') throw Error('Expected flank operation')
  op.edit.sector = gear.teeth
  expect(isDirectJournal(pending)).toBe(false)
}, 600000)

it('checks the seam proof, face references and undo prefix of a closed grid edit', async () => {
  const root = await execute({ action: 'create', stock: stockOptions.cylinder })
  const req = change(root, append('grid', { kind: 'merge-grid', faceIds: [0, 1, 2, 3] }))
  const result = await execute(req)
  expect(result.model.faces).toHaveLength(3)
  const step = result.steps[0]!
  expect(step.edit).toMatchObject({ kind: 'merge-grid', faceIds: root.model.topologyIds!.faces.slice(0, 4) })
  const report = step.report!
  expect(report.checkedSeams).toBe(4)
  const accept = valid(req, result)
  for (const patch of [
    { mergedFaceIds: [] },
    { mergedFaceIds: root.model.topologyIds!.faces.slice(0, 1) },
    { checkedSeams: 1 },
    { maxJetGapMm: 1 },
    { workUsed: 0 },
    { insertedKnots: -1 },
  ])
    expect(accept({ steps: [{ ...step, report: { ...report, ...patch } }] })).toBe(false)
  const open = await execute({ action: 'open', journal: result.document })
  const undo = await execute(change(open, { action: 'undo' }))
  expect(undo.model).toEqual(root.model)
  expect((await execute(change(undo, { action: 'redo' }))).resultHash).toBe(result.resultHash)
  const altered = structuredClone(undo.document)
  const event = altered.events[0]!.change
  if (event.type !== 'append' || event.edit.kind !== 'merge-grid') throw Error('Expected grid append')
  event.edit.faceIds[0] = event.edit.faceIds[1]!
  expect(isDirectJournal(altered)).toBe(false)
}, 180000)

it('checks the new faces of an edit that replaces faces by one', async () => {
  const root = await execute({ action: 'create', stock: { kind: 'block', min: [0, 0, 0], max: [20, 20, 10] } })
  const req = change(root, append('one', { kind: 'reface', faceIds: [0], join: 'best' }))
  const result = await execute(req)
  const step = result.steps[0]!,
    report = step.report!,
    made = report.filled![0]!
  expect(report.filled).toMatchObject([{ sides: 4, smooth: false }])
  expect(result.model.topologyIds!.faces).toContain(made.faceId)
  const accept = valid(req, result)
  expect(accept({})).toBe(true)
  for (const filled of [
    undefined,
    [],
    [made, made],
    [{ ...made, faceId: root.model.topologyIds!.faces[0]! }],
    [{ ...made, sides: 0 }],
    [{ ...made, offMm: 1 }],
  ])
    expect(accept({ steps: [{ ...step, report: { ...report, filled } }] })).toBe(false)
  const undo = await execute(change(result, { action: 'undo' }))
  expect((await execute(change(undo, { action: 'redo' }))).resultHash).toBe(result.resultHash)
}, 180000)

it('gives a round another radius and takes it away', async () => {
  const root = await execute({ action: 'create', stock: { kind: 'block', min: [0, 0, 0], max: [20, 20, 10] } })
  const round = await execute(change(root, append('round', { kind: 'fillet', edge: 0, radiusMm: 2 })))
  const face = round.model.faces.findIndex(f => f.surface.degreeU > 1 || f.surface.degreeV > 1)
  const req = change(round, append('wider', { kind: 'resize-round', faceIds: [face], radiusMm: 3, connected: true }))
  const result = await execute(req)
  const step = result.steps[1]!,
    report = step.report!
  expect(report).toMatchObject({ roundedEdges: 1, keptEdges: 0, oldRadiiMm: [expect.closeTo(2), expect.closeTo(2)] })
  const volume = (model: NurbsBrep) => analyzeNurbsBrep(model).signedVolumeMm3
  const length = (volume(round.model) - volume(result.model)) / ((1 - Math.PI / 4) * (9 - 4))
  expect(Math.min(Math.abs(length - 20), Math.abs(length - 10))).toBeLessThan(1e-6)
  const accept = valid(req, result)
  expect(accept({})).toBe(true)
  for (const delta of [{ roundedEdges: 0 }, { keptEdges: -1 }, { oldRadiiMm: [2] }, { roundedEdges: undefined }])
    expect(accept({ steps: [result.steps[0], { ...step, report: { ...report, ...delta } }] })).toBe(false)
  const sharp = { kind: 'resize-round', faceIds: [face], radiusMm: 0, connected: true } as const
  const away = await execute(change(round, append('sharp', sharp)))
  expect(volume(away.model)).toBeCloseTo(4000, 6)
  expect(away.model.faces.length).toBe(6)
}, 180000)

it('keeps the turns of a modeled thread through the worker boundary and a STEP file', async () => {
  const root = await execute({ action: 'create', stock: { kind: 'block', min: [0, 0, 0], max: [20, 20, 10] } })
  const top = root.model.faces.findIndex(f => f.surface.controlPoints.flat().every(p => p[2] === 10))
  const edit = initialEdit('hole', root.model, top)
  if (edit.kind !== 'hole') throw Error('Expected a hole')
  threadHole(edit, 6, 1)
  setThreadForm(edit, 'modeled')
  const request = change(root, append('tap', edit))
  const tapped = await execute(request)
  const { removedMm3, thread } = tapped.steps[0]!.report!
  expect(thread).toMatchObject({ designation: 'M6×1', modeled: true, lengthMm: 10, turns: 10, minRemainingMm: 7 })
  const forge = (delta: object) => {
    const report = { ...tapped.steps[0]!.report!, thread: { ...thread!, ...delta } }
    return mainSolidResult(mainSolidExpectation({ kind: 'directHistory', request }), {
      ...tapped,
      steps: [{ ...tapped.steps[0]!, report }],
    })
  }
  expect(forge({})).toBe(true)
  for (const wrong of [{ turns: 9 }, { designation: 'M6×1-LH' }, { modeled: false }, { minorDiameterMm: 5 }])
    expect(forge(wrong), JSON.stringify(wrong)).toBe(false)

  const bored = await execute(
    change(root, append('tap', { ...edit, head: 'counterbore', headDiameterMm: 11, headDepthMm: 4 })),
  )
  expect(bored.steps[0]!.report!.thread).toMatchObject({ lengthMm: 6, turns: 6, minRemainingMm: 7 })
  // The length of a thread in a countersink is measured from the face; the cone reaches its core at 1.541 mm.
  const sunk = await execute(change(root, append('tap', { ...edit, head: 'countersink', headDiameterMm: 8 })))
  expect(sunk.steps[0]!.report!.thread).toMatchObject({
    lengthMm: 10,
    turns: 10,
    minRemainingMm: 7,
    spanMm: [expect.closeTo(1, 9), 10],
    leadInMm: [expect.closeTo(1.5412658773652743, 9), expect.closeTo(2.4587341226347257, 9)],
  })
  expect(sunk.steps[0]!.report!.removedMm3).toBeGreaterThan(removedMm3! + 15)
  // Below 6 mm of thread the hole goes on at the minor diameter to a conical point.
  const deep = { ...edit, through: false, depthMm: 8, pointAngleDeg: 118, thread: { ...edit.thread!, depthMm: 6 } }
  const partial = await execute(change(root, append('tap', deep)))
  expect(partial.steps[0]!.report!.thread).toMatchObject({ lengthMm: 6, turns: 6, spanMm: [0, 6], coreMm: 2 })
  const below = await execute(
    change(root, append('tap', { ...deep, through: true, head: 'counterbore', headDiameterMm: 11, headDepthMm: 2 })),
  )
  expect(below.steps[0]!.report!.thread).toMatchObject({ lengthMm: 4, spanMm: [2, 6], coreMm: 4 })
  const faded = await execute(
    change(
      root,
      append('tap', { ...deep, head: 'countersink', headDiameterMm: 8, thread: { ...deep.thread, runOutMm: 1.25 } }),
    ),
  )
  expect(faded.steps[0]!.report!.thread).toMatchObject({
    lengthMm: 6,
    spanMm: [expect.closeTo(1, 9), 6],
    runOutMm: 1.25,
    coreMm: 0.75,
  })
  // Two starts climb 2 mm in a turn and remove as much as one.
  const double = await execute(change(root, append('tap', { ...edit, thread: { ...edit.thread!, starts: 2 } })))
  expect(double.steps[0]!.report!.thread).toMatchObject({ designation: 'M6×Ph2P1', turns: 5 })
  expect(double.steps[0]!.report!.removedMm3! / removedMm3!).toBeCloseTo(1, 4)

  const volume = (model: NurbsBrep) => analyzeNurbsBrep(model).signedVolumeMm3
  for (const [body, removed] of [
    [tapped, removedMm3],
    [double, double.steps[0]!.report!.removedMm3],
    [bored, bored.steps[0]!.report!.removedMm3],
    [sunk, sunk.steps[0]!.report!.removedMm3],
    [partial, partial.steps[0]!.report!.removedMm3],
    [faded, faded.steps[0]!.report!.removedMm3],
    [below, below.steps[0]!.report!.removedMm3],
  ] as const) {
    const back = importDirectStepV9(exportDirectStepV9(body.model).text).model
    expect(back.faces).toHaveLength(body.model.faces.length)
    expect(volume(back)).toBeCloseTo(4000 - removed!, 4)
  }
}, 240000)

it('models a thread of more coils than 14', async () => {
  const root = await execute({ action: 'create', stock: { kind: 'block', min: [0, 0, 0], max: [20, 20, 40] } })
  const top = root.model.faces.findIndex(f => f.surface.controlPoints.flat().every(p => p[2] === 40))
  const edit = initialEdit('hole', root.model, top)
  if (edit.kind !== 'hole') throw Error('Expected a hole')
  threadHole(edit, 6, 1)
  setThreadForm(edit, 'modeled')
  const tapped = await execute(change(root, append('tap', edit)))
  expect(tapped.steps[0]!.report!.thread).toMatchObject({ designation: 'M6×1', turns: 40, lengthMm: 40 })
}, 240000)
