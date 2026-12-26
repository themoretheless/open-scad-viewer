import { beforeAll, describe, expect, it } from 'vitest'
import { createDrawingSheets, vectorDrawingPdf, type DrawingSheetOptions } from '../src/app/drawingSheets'
import { emptyDirectDocument, type DirectDocument } from '../src/app/directModeling'
import { drawingJournals, drawingThreads } from '../src/kernel/drawingThreads'
import { directHistory, type DirectState } from '../src/kernel/geometry/brep/directEdit'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { createSolidInstance } from '../src/kernel/solidInstances'
import { bodyOf, drill, threadedPlate } from './support/threadedPlate'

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
    state = threadedPlate()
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

  it('measures a thread in a countersink from the face and one in a counterbore from its floor', () => {
    const thread = { form: 'designation', diameterMm: 8, pitchMm: 1.25, left: false, depthMm: 9 } as const
    let sunk = directHistory({ action: 'create', model: { kind: 'block', min: [0, 0, 0], max: [60, 20, 12] } })
    sunk = drill(sunk, 'a', 15, { head: 'countersink', thread })
    sunk = drill(sunk, 'b', 42, { head: 'counterbore', thread })
    const document = { ...emptyDirectDocument(), bodies: [bodyOf(sunk)] }
    const [sheet] = createDrawingSheets(document.bodies, options(document))
    expect(callouts(sheet!.svg)).toEqual(['M8×1.25 depth 9', 'M8×1.25 depth 6'])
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
