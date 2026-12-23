import { readFileSync } from 'node:fs'
import { IDBFactory } from 'fake-indexeddb'
import { beforeAll, expect, it, vi } from 'vitest'
import {
  createSavedDrawingView,
  evaluateSavedDrawingView,
  parseSavedDrawingView,
  serializeSavedDrawingView,
} from '../src/app/associativeDrawing'
import { emptyDirectDocument, type DirectDocument } from '../src/app/directModeling'
import type { StepPmiReport } from '../src/kernel/cadStepPmi'
import { importStepForWorkbench } from '../src/kernel/cadStepRouting'
import { cylindricalDiameter } from '../src/kernel/cylindricalDiameter'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { directEditInWorker } from '../src/kernel/retainedCadClient'
import { inspectPmiBindings } from '../src/kernel/stepPmiDrawing'

const M1 = readFileSync('crates/cad-step/tests/fixtures/offset-bore-ap214.step', 'utf8')

beforeAll(async () => {
  vi.stubGlobal('indexedDB', new IDBFactory())
  await warmGeometryKernel()
})

it('updates saved M1 drawing view, section and units from Ø8 to Ø10 and marks lost bindings', async () => {
  const imported = importStepForWorkbench(M1)
  const model = imported.retainedModel!
  const boreIndex = model.faces.findIndex(f => cylindricalDiameter(f.surface) !== undefined)
  expect(boreIndex).toBeGreaterThanOrEqual(0)

  const docBefore: DirectDocument = {
    ...emptyDirectDocument(),
    bodies: [{ id: 'm1', name: 'M1', mesh: imported.bodies[0]!.mesh, brep: model }],
  }
  const saved = createSavedDrawingView(docBefore, 'm1', {
    title: 'M1 plate',
    views: ['front', 'top', 'iso'],
    section: { view: 'top', offset: 6, spacing: 2 },
    unit: 'mm',
    scale: 1,
    diameterFaceIndices: [boreIndex],
  })
  const reloaded = parseSavedDrawingView(serializeSavedDrawingView(saved))

  const before = evaluateSavedDrawingView(docBefore, reloaded)
  expect(before.dimensions[0]!.semantic.status).toBe('resolved')
  expect(before.dimensions[0]!.semantic.valueMm).toBeCloseTo(8, 5)
  expect(before.dimensions[0]!.display).toEqual({ text: 'Ø8 mm', unit: 'mm', lost: false })
  expect(before.drawing.views).toHaveLength(3)
  expect(before.drawing.views.some(v => v.segments.some(s => s.hidden))).toBe(true)
  expect(before.drawing.section?.rings.length).toBeGreaterThanOrEqual(2)
  expect(before.drawing.section?.hatch.length).toBeGreaterThan(0)
  expect(before.scale).toBe(1)
  expect(before.unit).toBe('mm')
  expect(before.drawing.svg).toContain('data-unit="mm"')
  expect(before.drawing.svg).toContain('data-scale="1"')
  expect(before.drawing.svg).toContain('data-binding-status="resolved"')
  expect(before.drawing.svg).toContain('Ø8 mm')

  // Apply Ø8 -> Ø10 edit and re-evaluate the reloaded saved view.
  const edited = await directEditInWorker({
    action: 'edit',
    model,
    id: 'm1',
    command: {
      action: 'commit',
      change: {
        type: 'append',
        id: 'resize',
        edit: { kind: 'offset', scope: 'strict', face: boreIndex, distanceMm: 1 },
      },
    },
  })
  const docAfter: DirectDocument = {
    ...emptyDirectDocument(),
    bodies: [{ id: 'm1', name: 'M1', mesh: edited.mesh, brep: edited.model, directJournal: edited.document }],
  }
  const after = evaluateSavedDrawingView(docAfter, reloaded)
  expect(after.dimensions[0]!.semantic.status).toBe('resolved')
  expect(after.dimensions[0]!.semantic.valueMm).toBeCloseTo(10, 5)
  expect(after.dimensions[0]!.display).toEqual({ text: 'Ø10 mm', unit: 'mm', lost: false })
  expect(after.drawing.views).toHaveLength(3)
  expect(after.drawing.views.some(v => v.segments.some(s => s.hidden))).toBe(true)
  expect(after.scale).toBe(1)
  expect(after.unit).toBe('mm')
  expect(Math.abs(before.drawing.section!.area - after.drawing.section!.area - Math.PI * 9)).toBeLessThan(1.5)
  expect(after.drawing.svg).toContain('Ø10 mm')

  // Unit switch mm -> cm keeps semantic value in mm while updating display text and SVG metadata.
  const inCm = evaluateSavedDrawingView(docAfter, { ...reloaded, unit: 'cm' })
  expect(inCm.dimensions[0]!.semantic.valueMm).toBeCloseTo(10, 5)
  expect(inCm.dimensions[0]!.display.text).toBe('Ø1 cm')
  expect(inCm.drawing.svg).toContain('data-unit="cm"')
  expect(inCm.drawing.svg).toContain('Ø1 cm')

  // Case A: lost geometric binding marks semantic status lost and renders alert metadata in SVG.
  const lostFaceId = edited.model.topologyIds!.faces[boreIndex]!
  const docLost: DirectDocument = {
    ...docAfter,
    bodies: [
      {
        ...docAfter.bodies[0]!,
        brep: {
          ...edited.model,
          topologyIds: {
            ...edited.model.topologyIds!,
            faces: edited.model.topologyIds!.faces.map(id => (id === lostFaceId ? 'f:replaced' : id)),
          },
        },
      },
    ],
  }
  const lostView = evaluateSavedDrawingView(docLost, reloaded)
  expect(lostView.dimensions[0]!.semantic.status).toBe('lost')
  expect(lostView.dimensions[0]!.semantic.valueMm).toBeNull()
  expect(lostView.dimensions[0]!.display.lost).toBe(true)
  expect(lostView.drawing.svg).toContain('data-binding-status="lost"')
  expect(lostView.drawing.svg).toContain('[LOST:')

  // Case B: inspectPmiBindings separates geometric binding, graphical presentation and semantic PMI.
  const report: StepPmiReport = {
    schema: 'step-bound-pmi/1',
    graphIdentity: 'g1',
    status: 'semantic',
    units: 'mm',
    faceIds: ['f:live'],
    error: null,
    permitsTopologyChange: false,
    pmi: {
      schema: 'open-scad-viewer.step-pmi.v1',
      capability: 'step-ap242-semantic-pmi/1',
      tolerances: [
        {
          entity: 10,
          name: 'flat',
          description: '',
          faceId: 'f:live',
          shapeAspect: 1,
          kind: 'FLATNESS_TOLERANCE',
          magnitude: 0.02,
          modifiers: [],
          datumReferences: [],
        },
        {
          entity: 11,
          name: 'cyl',
          description: '',
          faceId: 'f:gone',
          shapeAspect: 2,
          kind: 'CYLINDRICITY_TOLERANCE',
          magnitude: 0.05,
          modifiers: [],
          datumReferences: [],
        },
      ],
      datumFeatures: [{ entity: 12, label: 'A', faceId: 'f:live', datumEntity: 1, shapeAspect: 3 }],
      shapeAspects: [],
      shapeAspectRelationships: [],
      shapeAspectToFace: {},
      diagnostics: [],
      presentationPolylines: [{ sourceEntity: 20, semanticEntity: 10, points: [[0, 0, 0]], role: 'leader' }],
    },
  }
  const inspected = inspectPmiBindings(report)
  expect(inspected.entries).toEqual([
    { entity: 10, role: 'tolerance', faceId: 'f:live', bound: true, hasPresentation: true },
    { entity: 11, role: 'tolerance', faceId: 'f:gone', bound: false, hasPresentation: false },
    { entity: 12, role: 'datum', faceId: 'f:live', bound: true, hasPresentation: false },
  ])
  expect(inspected.lost).toEqual([
    { entity: 11, role: 'tolerance', faceId: 'f:gone', bound: false, hasPresentation: false },
  ])
}, 120_000)
