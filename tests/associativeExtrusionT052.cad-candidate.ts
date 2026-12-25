import { readFileSync } from 'node:fs'
import { IDBFactory } from 'fake-indexeddb'
import { beforeAll, expect, it, vi } from 'vitest'
import {
  createSketchProjectionLink,
  rebuildAssociativeExtrusion,
  rebuildProjectedSketches,
} from '../src/app/associativeExtrusion'
import { brepFacePlane, planarFaceTargetAtTriangle, planarFaceTargets } from '../src/app/directExtrusion'
import { emptyDirectDocument, type DirectBody, type DirectDocument } from '../src/app/directModeling'
import { xyPlane } from '../src/app/directSketchGeometry'
import { captureFaceSelection, extractLineageFromSteps } from '../src/app/persistentFaceSelection'
import { faceDiagonal, stockOptions } from '../src/features/directModeler/directEditForm'
import { importStepForWorkbench } from '../src/kernel/cadStepRouting'
import { cylindricalDiameter } from '../src/kernel/cylindricalDiameter'
import { analyzeNurbsBrep, tessellateNurbsBrep, transformNurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { directEditInWorker } from '../src/kernel/retainedCadClient'

const M1 = readFileSync('crates/cad-step/tests/fixtures/offset-bore-ap214.step', 'utf8')

function findTopFaceIndex(body: DirectBody): number {
  const idx = body.brep!.faces.findIndex(f => {
    const plane = brepFacePlane(f.surface.controlPoints, Math.max(body.brep!.toleranceMm * 10, 1e-6))
    return !!plane && Math.abs(plane.normal[2]!) > 0.99 && plane.origin[2]! > 10
  })
  expect(idx).toBeGreaterThanOrEqual(0)
  return idx
}

beforeAll(async () => {
  vi.stubGlobal('indexedDB', new IDBFactory())
  await warmGeometryKernel()
})

it('uses topologyFaceIds for O(1) planar target lookup and attaches PersistentFaceRef bindings (I-10, I-11)', async () => {
  const root = await directEditInWorker({ action: 'create', stock: stockOptions.block })
  const split = await directEditInWorker({
    action: 'edit',
    id: 'block',
    model: root.model,
    journal: root.document,
    command: {
      action: 'commit',
      change: {
        type: 'append',
        id: 'split_0',
        edit: { kind: 'split-face', face: 0, vertices: faceDiagonal(root.model, 0) },
      },
    },
  })
  const body: DirectBody = { id: 'block', name: 'Block', brep: split.model, mesh: split.mesh }
  const targets = planarFaceTargets(body)
  expect(targets.length).toBe(7)
  for (const target of targets) {
    expect(target.faceId).toBeDefined()
    expect(target.binding).toMatchObject({ bodyId: 'block', occurrencePath: ['block'], faceId: target.faceId })
  }

  // Click a triangle belonging specifically to the second split child face (coplanar with the first!).
  const childId = split.steps[0]!.report!.childIds![1]!
  const expectedIndex = split.model.topologyIds!.faces.indexOf(childId)
  const triIndex = split.mesh.topologyFaceIds!.indexOf(childId)
  expect(triIndex).toBeGreaterThanOrEqual(0)
  const hit = planarFaceTargetAtTriangle(body, triIndex)
  expect(hit).not.toBeNull()
  expect(hit!.face).toBe(expectedIndex)
  expect(hit!.faceId).toBe(childId)
  expect(hit!.binding!.faceId).toBe(childId)
})

const stubQuad: [number, number][] = [
  [0, 0],
  [1, 0],
  [1, 1],
  [0, 1],
]

function circleStub(cx: number, cy: number, r: number, n = 16): [number, number][] {
  return Array.from({ length: n }, (_, i) => {
    const a = (i / n) * Math.PI * 2
    return [cx + r * Math.cos(a), cy + r * Math.sin(a)] as [number, number]
  })
}

it('rebuilds projection and up-to-face extrusion on M1 bore/shift and carrier cap offset, switches cut target cleanly, and reports broken links (T05.2)', async () => {
  const imported = importStepForWorkbench(M1)
  const m1Body: DirectBody = { id: 'm1', name: 'M1', brep: imported.retainedModel!, mesh: imported.bodies[0]!.mesh }
  const bRoot = await directEditInWorker({
    action: 'create',
    stock: { kind: 'block', min: [100, 0, 0], max: [160, 50, 12] },
  })
  const compB: DirectBody = {
    id: 'comp-b',
    name: 'comp-b',
    brep: bRoot.model,
    mesh: bRoot.mesh,
    directJournal: bRoot.document,
  }
  const cRoot = await directEditInWorker({
    action: 'create',
    stock: { kind: 'cylinder', origin: [200, 25, 0], axis: [0, 0, 1], radius: 12, heights: [0, 12] },
  })
  const compC: DirectBody = {
    id: 'comp-c',
    name: 'comp-c',
    brep: cRoot.model,
    mesh: cRoot.mesh,
    directJournal: cRoot.document,
  }

  const doc: DirectDocument = {
    ...emptyDirectDocument(),
    bodies: [m1Body, compB, compC],
    sketches: [
      {
        id: 'proj-m1',
        name: 'Projected M1',
        closed: true,
        points: stubQuad,
        plane: xyPlane(),
      },
      {
        id: 'proj-b',
        name: 'Projected B',
        closed: true,
        points: stubQuad,
        plane: xyPlane(),
      },
      {
        id: 'proj-c',
        name: 'Projected C',
        closed: true,
        points: circleStub(200, 25, 12),
        analytic: { kind: 'circle', center: [200, 25], radius: 12, start: 0, sweep: 360 },
        plane: xyPlane(),
      },
      {
        id: 'cut-b',
        name: 'Cut B',
        closed: true,
        points: circleStub(130, 25, 4),
        analytic: { kind: 'circle', center: [130, 25], radius: 4, start: 0, sweep: 360 },
        plane: xyPlane(),
      },
      {
        id: 'cut-m1',
        name: 'Cut M1',
        closed: true,
        points: circleStub(60, 25, 4),
        analytic: { kind: 'circle', center: [60, 25], radius: 4, start: 0, sweep: 360 },
        plane: xyPlane(),
      },
    ],
  }

  const m1TopFaceIdx = findTopFaceIndex(m1Body)
  const m1TopRef = captureFaceSelection(doc, 'm1', m1TopFaceIdx)
  const m1ProjLink = createSketchProjectionLink(doc, 'm1', m1TopFaceIdx, xyPlane(), 'proj-m1-top')

  const bTopFaceIdx = findTopFaceIndex(compB)
  const bTopRef = captureFaceSelection(doc, 'comp-b', bTopFaceIdx)
  const bProjLink = createSketchProjectionLink(doc, 'comp-b', bTopFaceIdx, xyPlane(), 'proj-b-top')

  const cTopFaceIdx = findTopFaceIndex(compC)
  const cTopRef = captureFaceSelection(doc, 'comp-c', cTopFaceIdx)

  // 1) Initial projection + up-to-face extrusion in 'new' body mode for both M1 and comp-b.
  const m1Feature = {
    id: 'boss-m1',
    operation: 'new' as const,
    sketchIds: ['proj-m1'],
    projectionLink: m1ProjLink,
    offset: 0,
    upTo: { kind: 'face' as const, target: m1TopRef },
    targetId: '',
  }
  const initialM1 = rebuildAssociativeExtrusion(doc, m1Feature)
  expect(initialM1.status).toBe('ok')
  if (initialM1.status === 'ok') {
    expect(initialM1.heightMm).toBeCloseTo(12, 5)
    expect(initialM1.document.bodies.some(b => b.id === 'boss-m1')).toBe(true)
    expect(initialM1.document.bodies.find(b => b.id === 'comp-b')).toEqual(compB)
  }

  const bFeature = {
    id: 'boss-b',
    operation: 'new' as const,
    sketchIds: ['proj-b'],
    projectionLink: bProjLink,
    offset: 0,
    upTo: { kind: 'face' as const, target: bTopRef },
    targetId: '',
  }
  const initialB = rebuildAssociativeExtrusion(doc, bFeature)
  expect(initialB.status).toBe('ok')
  if (initialB.status === 'ok') {
    expect(initialB.heightMm).toBeCloseTo(12, 5)
    expect(initialB.document.bodies.some(b => b.id === 'boss-b')).toBe(true)
    expect(initialB.document.bodies.find(b => b.id === 'm1')).toEqual(m1Body)
  }

  // comp-c's cylinder rim consists of open rational arcs in B-rep, so extrude a closed circle profile up to cTopRef.
  const cFeature = {
    id: 'boss-c',
    operation: 'new' as const,
    sketchIds: ['proj-c'],
    offset: 0,
    upTo: { kind: 'face' as const, target: cTopRef },
    targetId: '',
  }
  const initialC = rebuildAssociativeExtrusion(doc, cFeature)
  expect(initialC.status).toBe('ok')
  if (initialC.status === 'ok') {
    expect(initialC.heightMm).toBeCloseTo(12, 5)
    expect(initialC.document.bodies.some(b => b.id === 'boss-c')).toBe(true)
    expect(initialC.document.bodies.find(b => b.id === 'm1')).toEqual(m1Body)
    expect(initialC.document.bodies.find(b => b.id === 'comp-b')).toEqual(compB)
  }

  // 2a) M1 direct-edit bore Ø8 -> Ø10 (offset, scope: 'strict') updates projected bore circle sketch (r=4 -> r=5).
  const initialProjM1 = rebuildProjectedSketches(doc, m1ProjLink)
  expect(initialProjM1.status).toBe('resolved')
  if (initialProjM1.status === 'resolved') {
    const circle = initialProjM1.sketches.find(s => s.analytic?.kind === 'circle')
    expect(circle?.analytic?.radius).toBeCloseTo(4, 4)
  }
  const m1BoreIdx = m1Body.brep!.faces.findIndex(f => cylindricalDiameter(f.surface) !== undefined)
  expect(m1BoreIdx).toBeGreaterThanOrEqual(0)
  const boreEditedM1 = await directEditInWorker({
    action: 'edit',
    id: 'm1',
    model: m1Body.brep!,
    command: {
      action: 'commit',
      change: {
        type: 'append',
        id: 'resize-bore',
        edit: { kind: 'offset', scope: 'strict', face: m1BoreIdx, distanceMm: 1 },
      },
    },
  })
  const docBoreM1: DirectDocument = {
    ...doc,
    bodies: [
      { id: 'm1', name: 'M1', brep: boreEditedM1.model, mesh: boreEditedM1.mesh, directJournal: boreEditedM1.document },
      compB,
      compC,
    ],
  }
  const rebuiltProjM1 = rebuildProjectedSketches(docBoreM1, m1ProjLink)
  expect(rebuiltProjM1.status).toBe('resolved')
  if (rebuiltProjM1.status === 'resolved') {
    const circle = rebuiltProjM1.sketches.find(s => s.analytic?.kind === 'circle')
    expect(circle?.analytic?.radius).toBeCloseTo(5, 4)
  }

  // 2b) M1 support-face move via rigid body translation (Z=12 -> Z=16; move-face/1 admits straight edges only).
  const shiftedM1Raw = transformNurbsBrep(m1Body.brep!, [
    [1, 0, 0, 0],
    [0, 1, 0, 0],
    [0, 0, 1, 4],
    [0, 0, 0, 1],
  ])
  const shiftedM1Brep = shiftedM1Raw.topologyIds
    ? shiftedM1Raw
    : { ...shiftedM1Raw, ...(m1Body.brep!.topologyIds ? { topologyIds: m1Body.brep!.topologyIds } : {}) }
  const docShiftedM1: DirectDocument = {
    ...doc,
    bodies: [{ id: 'm1', name: 'M1', brep: shiftedM1Brep, mesh: tessellateNurbsBrep(shiftedM1Brep, 6) }, compB, compC],
  }
  const rebuiltM1 = rebuildAssociativeExtrusion(docShiftedM1, m1Feature)
  expect(rebuiltM1.status).toBe('ok')
  if (rebuiltM1.status === 'ok') {
    expect(rebuiltM1.heightMm).toBeCloseTo(16, 4)
    expect(rebuiltM1.historyEntry.status).toBe('ok')
    expect(rebuiltM1.document.bodies.find(b => b.id === 'comp-b')).toEqual(compB)
  }

  // 2c) Real directEditInWorker planar cap offset (scope: 'carrier') on comp-c preserves topologyIds (Z=12 -> Z=16).
  const movedC = await directEditInWorker({
    action: 'edit',
    id: 'comp-c',
    model: compC.brep!,
    journal: compC.directJournal!,
    command: {
      action: 'commit',
      change: {
        type: 'append',
        id: 'extend-c',
        edit: { kind: 'offset', scope: 'carrier', face: cTopFaceIdx, distanceMm: 4 },
      },
    },
  })
  const docMovedC: DirectDocument = {
    ...doc,
    bodies: [
      m1Body,
      compB,
      { id: 'comp-c', name: 'comp-c', brep: movedC.model, mesh: movedC.mesh, directJournal: movedC.document },
    ],
  }
  const rebuiltC = rebuildAssociativeExtrusion(docMovedC, cFeature)
  expect(rebuiltC.status).toBe('ok')
  if (rebuiltC.status === 'ok') {
    expect(rebuiltC.heightMm).toBeCloseTo(16, 4)
    expect(rebuiltC.historyEntry.status).toBe('ok')
    expect(rebuiltC.document.bodies.find(b => b.id === 'm1')).toEqual(m1Body)
    expect(rebuiltC.document.bodies.find(b => b.id === 'comp-b')).toEqual(compB)
  }

  // 3) Boolean difference cut on comp-b leaves M1 untouched; switching target to m1 leaves comp-b untouched.
  const m1VolBefore = analyzeNurbsBrep(m1Body.brep!).signedVolumeMm3
  const bVolBefore = analyzeNurbsBrep(compB.brep!).signedVolumeMm3
  const cutB = rebuildAssociativeExtrusion(doc, {
    id: 'cut-op-b',
    operation: 'difference',
    sketchIds: ['cut-b'],
    offset: 0,
    upTo: { kind: 'body', bodyId: 'comp-b', side: 'far' },
    targetId: 'comp-b',
  })
  expect(cutB.status).toBe('ok')
  if (cutB.status === 'ok') {
    expect(analyzeNurbsBrep(cutB.document.bodies.find(b => b.id === 'comp-b')!.brep!).signedVolumeMm3).toBeCloseTo(
      bVolBefore - 12 * Math.PI * 16,
      1,
    )
    expect(analyzeNurbsBrep(cutB.document.bodies.find(b => b.id === 'm1')!.brep!).signedVolumeMm3).toBeCloseTo(
      m1VolBefore,
      4,
    )
  }

  const cutM1 = rebuildAssociativeExtrusion(doc, {
    id: 'cut-op-m1',
    operation: 'difference',
    sketchIds: ['cut-m1'],
    offset: 0,
    upTo: { kind: 'body', bodyId: 'm1', side: 'far' },
    targetId: 'm1',
  })
  expect(cutM1.status).toBe('ok')
  if (cutM1.status === 'ok') {
    expect(analyzeNurbsBrep(cutM1.document.bodies.find(b => b.id === 'm1')!.brep!).signedVolumeMm3).toBeCloseTo(
      m1VolBefore - 12 * Math.PI * 16,
      1,
    )
    expect(analyzeNurbsBrep(cutM1.document.bodies.find(b => b.id === 'comp-b')!.brep!).signedVolumeMm3).toBeCloseTo(
      bVolBefore,
      4,
    )
  }

  // 4a) Split comp-b's referenced planar face -> broken link reported as split-descendants in history.
  const splitB = await directEditInWorker({
    action: 'edit',
    id: 'comp-b',
    model: compB.brep!,
    journal: compB.directJournal!,
    command: {
      action: 'commit',
      change: {
        type: 'append',
        id: 'split-top-b',
        edit: { kind: 'split-face', face: bTopFaceIdx, vertices: faceDiagonal(compB.brep!, bTopFaceIdx) },
      },
    },
  })
  const docSplitB: DirectDocument = {
    ...doc,
    bodies: [
      m1Body,
      { id: 'comp-b', name: 'comp-b', brep: splitB.model, mesh: splitB.mesh, directJournal: splitB.document },
      compC,
    ],
  }
  const splitRes = rebuildAssociativeExtrusion(docSplitB, bFeature, extractLineageFromSteps(splitB.steps))
  expect(splitRes.status).toBe('broken')
  expect(splitRes.historyEntry.status).toBe('broken')
  expect(splitRes.historyEntry.stage).toBe('projection')
  expect(splitRes.historyEntry.reason).toBe('split-descendants')
  expect(splitRes.historyEntry.brokenRef?.faceId).toBe(bTopRef.faceId)
  expect(splitRes.document).toBe(docSplitB)

  // 4b) Real move-face/1 ID re-mint via planar offset (scope: 'local') on comp-b -> broken link reported as face-deleted.
  const movedB = await directEditInWorker({
    action: 'edit',
    id: 'comp-b',
    model: compB.brep!,
    journal: compB.directJournal!,
    command: {
      action: 'commit',
      change: {
        type: 'append',
        id: 'extend-b',
        edit: { kind: 'offset', scope: 'local', face: bTopFaceIdx, distanceMm: 4 },
      },
    },
  })
  const docMovedB: DirectDocument = {
    ...doc,
    bodies: [
      m1Body,
      { id: 'comp-b', name: 'comp-b', brep: movedB.model, mesh: movedB.mesh, directJournal: movedB.document },
      compC,
    ],
  }
  const deletedRes = rebuildAssociativeExtrusion(docMovedB, bFeature)
  expect(deletedRes.status).toBe('broken')
  expect(deletedRes.historyEntry.status).toBe('broken')
  expect(deletedRes.historyEntry.stage).toBe('projection')
  expect(deletedRes.historyEntry.reason).toBe('face-deleted')
  expect(deletedRes.historyEntry.brokenRef?.faceId).toBe(bTopRef.faceId)
  expect(deletedRes.document).toBe(docMovedB)
}, 120_000)
