import { beforeAll, describe, expect, it } from 'vitest'
import { createDrawingSheets, vectorDrawingPdf, type DrawingSheetOptions } from '../src/app/drawingSheets'
import { emptyDirectDocument, type DirectBody, type DirectDocument } from '../src/app/directModeling'
import { drawingJournals, drawingThreads } from '../src/kernel/drawingThreads'
import { tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { directHistory, type DirectState, type DrilledHoleEdit } from '../src/kernel/geometry/brep/directEdit'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { createSolidInstance } from '../src/kernel/solidInstances'

const top = ({ model }: DirectState) =>
  model.faces.findIndex(face => face.surface.controlPoints.flat().every(point => Math.abs(point[2]! - 12) < 1e-9))
const drill = (state: DirectState, id: string, x: number, change: Partial<DrilledHoleEdit> = {}) =>
  directHistory({
    action: 'commit',
    document: state.document,
    change: {
      type: 'append',
      id,
      edit: {
        kind: 'hole',
        face: top(state),
        centerMm: [x, 10, 12],
        diameterMm: 6.8,
        through: true,
        depthMm: 9,
        head: 'none',
        headDiameterMm: 12,
        headDepthMm: 3,
        headAngleDeg: 90,
        pointAngleDeg: 118,
        thread: { form: 'designation', diameterMm: 8, pitchMm: 1.25, left: false, depthMm: null },
        ...change,
      },
    },
  })
const bodyOf = ({ model, document }: DirectState): DirectBody => {
  const { positions, indices } = tessellateNurbsBrep(model, 8)
  return { id: 'plate', name: 'Пластина', brep: model, mesh: { positions, indices }, directJournal: document }
}
const options = (document: DirectDocument): DrawingSheetOptions => ({
  template: 'A4',
  scale: 1,
  fit: true,
  title: 'Plate',
  author: '',
  perBody: false,
  occlusion: 'brep',
  journals: drawingJournals(document, document.bodies),
})
const callouts = (svg: string) => [...svg.matchAll(/data-thread-callout.*?<text[^>]*>([^<]*)</g)].map(match => match[1])

describe('threads of a drawing', () => {
  let state: DirectState
  beforeAll(async () => {
    await warmGeometryKernel()
    state = directHistory({ action: 'create', model: { kind: 'block', min: [0, 0, 0], max: [60, 20, 12] } })
    state = drill(state, 'a', 10)
    state = drill(state, 'b', 30)
    const thread = { form: 'designation', diameterMm: 6, pitchMm: 1, left: true, depthMm: 7 } as const
    state = drill(state, 'c', 50, { through: false, diameterMm: 5, thread })
  })

  it('marks every designated thread and names equal ones once', () => {
    const document = { ...emptyDirectDocument(), bodies: [bodyOf(state)] }
    const [sheet] = createDrawingSheets(document.bodies, options(document))
    // Three quarters of each of the three circles are seen from above.
    expect(sheet!.svg.match(/data-thread="true" stroke-width="[^"]*"\/>/g)).toHaveLength(9)
    expect(callouts(sheet!.svg)).toEqual(['2× M8×1.25', 'M6×1-LH depth 7'])
    expect(sheet!.svg).toContain('Scale 1:1')
    const [russian] = createDrawingSheets(document.bodies, {
      ...options(document),
      locale: 'ru',
      scale: 0.5,
      fit: false,
    })
    expect(callouts(russian!.svg)).toEqual(['2× M8×1.25', 'M6×1-LH глубина 7'])
    expect(russian!.svg).toContain('Масштаб 1:2')
    expect(new TextDecoder().decode(vectorDrawingPdf([russian!]).slice(0, 5))).toBe('%PDF-')
  })

  it('leaves out a thread whose hole is gone and follows a linked copy', () => {
    const suppressed = directHistory({
      action: 'commit',
      document: state.document,
      change: { type: 'suppress', id: 'c', suppressed: true },
    })
    let document: DirectDocument = { ...emptyDirectDocument(), bodies: [bodyOf(suppressed)] }
    expect(drawingThreads(drawingJournals(document, document.bodies))).toHaveLength(2)
    const turned = [
      [0, 0, 1, 100],
      [1, 0, 0, 0],
      [0, 1, 0, 0],
      [0, 0, 0, 1],
    ]
    document = createSolidInstance(document, 'plate', 'copy', turned)
    const copies = drawingThreads(drawingJournals(document, document.bodies)).filter(t => t.bodyId === 'copy')
    expect(copies.map(({ originMm }) => originMm)).toEqual([
      [112, 10, 10],
      [112, 30, 10],
    ])
    expect(copies[0]!.direction).toEqual([-1, 0, 0])
    const [sheet] = createDrawingSheets(document.bodies, options(document))
    expect(callouts(sheet!.svg)).toEqual(['2× M8×1.25', '2× M8×1.25'])
  })

  it('draws a modeled thread as a bore with the same marks', () => {
    let modeled = directHistory({ action: 'create', model: { kind: 'block', min: [0, 0, 0], max: [20, 20, 12] } })
    const thread = { form: 'modeled', diameterMm: 8, pitchMm: 2, left: false, depthMm: null } as const
    modeled = drill(modeled, 'a', 10, { diameterMm: 6, thread })
    const document = { ...emptyDirectDocument(), bodies: [bodyOf(modeled)] }
    const [sheet] = createDrawingSheets(document.bodies, { ...options(document), occlusion: 'mesh' })
    // The outline of the block, the bore and the thread, instead of thousands of edges of the turns.
    expect(sheet!.svg.match(/<path d="[^"]*A3\.8/g)).toBeNull()
    expect(sheet!.svg.match(/ data-thread="true"[^>]*>/g)!.length).toBeGreaterThanOrEqual(7)
    expect(sheet!.svg.match(/<path /g)!.length).toBeLessThan(80)
    expect(callouts(sheet!.svg)).toEqual(['M8×2'])
  })
})
