import { beforeAll, describe, expect, it } from 'vitest'
import { emptyDirectDocument, type DirectBody, type DirectDocument } from '../src/app/directModeling'
import { createDrawingSheets } from '../src/app/drawingSheets'
import {
  bossThreadEdit,
  roundEnd,
  setBossChamfer,
  setBossForm,
  setRunOut,
} from '../src/features/directModeler/directEditForm'
import { importDirectStepV9 } from '../src/kernel/cadNurbsStep'
import { drawingJournals, drawingThreads, modeledThread } from '../src/kernel/drawingThreads'
import { tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { directHistory, type BossThreadEdit, type DirectState } from '../src/kernel/geometry/brep/directEdit'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { executeRetainedCad } from '../src/kernel/retainedCad'
import { directEditPreview, type DirectEditRequest } from '../src/kernel/directEditPreview'
import { runStepPmi } from '../src/kernel/stepPmiDrawing'
import { validDirectEdit } from '../src/kernel/mainSolidProtocol/results/directEdit'
import { bodyOf } from './support/threadedPlate'

const rod = (radius: number, height: number) =>
  directHistory({
    action: 'create',
    model: { kind: 'cylinder', origin: [0, 0, 0], axis: [0, 0, 1], radius, heights: [0, height] },
  })

/** Append the thread the way the panel does, with the checks of its answer. */
function commitEdit(state: DirectState, edit: BossThreadEdit): DirectState {
  const change = { type: 'append', id: 'thread', edit } as const
  const request: DirectEditRequest = {
    action: 'edit',
    id: 'rod',
    model: state.model,
    journal: state.document,
    command: { action: 'commit', change },
  }
  const preview = directEditPreview(request)
  expect(validDirectEdit(request, preview)).toBe(true)
  return preview
}

describe('external thread on a boss', () => {
  let body: DirectBody
  let document: DirectDocument
  beforeAll(async () => {
    await warmGeometryKernel()
    const stock = rod(4, 30)
    const edit = bossThreadEdit(stock.model, 0)
    expect(edit).toMatchObject({ pitchMm: 1.25, lengthMm: 12, starts: 1, left: false })
    expect(bossThreadEdit(rod(10, 15).model, 0)).toMatchObject({ pitchMm: 2.5, lengthMm: 12 })
    expect(roundEnd(stock.model, edit.face as number)).toBeCloseTo(8, 9)
    body = bodyOf(commitEdit(stock, edit))
    document = { ...emptyDirectDocument(), bodies: [body] }
  })

  it('is written to STEP with its designation on the turns', async () => {
    const [journal] = drawingJournals(document, [body])
    const answer = await executeRetainedCad({ kind: 'stepExport', request: { scope: 'body', body, journal: journal! } })
    const { text } = answer as { text: string }
    expect(text).toContain("DESCRIPTIVE_REPRESENTATION_ITEM('Thread','M8\\X2\\00D7\\X0\\1.25')")
    const [, faces] = /SET_REPRESENTATION_ITEM\(([^)]*)\)/.exec(text)!
    expect(faces!.split(',')).toHaveLength(body.brep!.faces.length - 7)
    expect(importDirectStepV9(text).model.faces).toHaveLength(body.brep!.faces.length)
  })

  it('is drawn as a rod with a callout of its length', () => {
    const journals = drawingJournals(document, [body])
    expect(drawingThreads(journals)).toMatchObject([{ external: true, diameterMm: 8, lengthMm: 12, through: false }])
    const [sheet] = createDrawingSheets([body], {
      template: 'A4',
      scale: 1,
      fit: true,
      title: 'Rod',
      author: '',
      perBody: false,
      journals,
    })
    expect(sheet!.svg).toContain('>M8×1.25 length 12<')
    expect(sheet!.svg.match(/<path /g)!.length).toBeLessThan(80)
  })

  it('starts with a chamfer that a drawing shows and runs out to its shank', async () => {
    const stock = rod(4, 30)
    const edit = bossThreadEdit(stock.model, 0)
    setBossChamfer(edit, true)
    setRunOut(edit, true)
    expect(edit.runOutMm).toBe(1.56)
    expect(edit.chamferMm).toBe(0.94)
    const chamfered = bodyOf(commitEdit(stock, edit))
    const own = { ...document, bodies: [chamfered] }
    const journals = drawingJournals(own, [chamfered])
    expect(drawingThreads(journals)).toMatchObject([
      { lengthMm: 12, leadInMm: [0.94, expect.closeTo(3.06, 9)], runOutMm: 1.56 },
    ])
    const answer = await executeRetainedCad({
      kind: 'stepExport',
      request: { scope: 'body', body: chamfered, journal: journals[0]! },
    })
    const { text } = answer as { text: string }
    // The faces of the cone, the end, the shank and the far end do not carry the designation.
    const cones = chamfered.brep!.faces.filter(({ surface: s }) =>
      s.controlPoints.every(row => row.every(p => Math.abs(p[2]! - row[0]![2]!) < 1e-12)),
    ).length
    expect(cones).toBeGreaterThanOrEqual(2)
    const [, faces] = /SET_REPRESENTATION_ITEM\(([^)]*)\)/.exec(text)!
    expect(faces!.split(',').length).toBeLessThanOrEqual(chamfered.brep!.faces.length - 7 - 2)
    expect(importDirectStepV9(text).model.faces).toHaveLength(chamfered.brep!.faces.length)
    const draw = (shown: DirectBody) =>
      createDrawingSheets([shown], {
        template: 'A4',
        scale: 1,
        fit: true,
        title: 'Rod',
        author: '',
        perBody: false,
        journals: drawingJournals({ ...document, bodies: [shown] }, [shown]),
      })[0]!.svg
    expect(draw(chamfered)).toContain('>M8×1.25 length 12<')
    expect(draw(chamfered).match(/<path /g)!.length).toBeGreaterThan(draw(body).match(/<path /g)!.length)
    setBossForm(edit, 'designation')
    expect(edit).not.toHaveProperty('chamferMm')
    expect(edit).not.toHaveProperty('runOutMm')
  })

  it('can be a designation on a plain rod', async () => {
    const stock = rod(4, 30)
    const named = commitEdit(stock, { ...bossThreadEdit(stock.model, 0), form: 'designation', lengthMm: 20 })
    expect(named.model).toEqual(stock.model)
    const plain = bodyOf(named)
    const journals = drawingJournals({ ...document, bodies: [plain] }, [plain])
    const journal = journals[0]!
    expect(modeledThread(journal)).toBe(false)
    expect(drawingThreads(journals)).toMatchObject([{ external: true, modeled: false, lengthMm: 20 }])
    const answer = await executeRetainedCad({ kind: 'stepExport', request: { scope: 'body', body: plain, journal } })
    const { text } = answer as { text: string }
    const { shapeAspects } = runStepPmi({ action: 'read', text }).report.pmi!
    expect(shapeAspects).toMatchObject([
      { name: 'M8×1.25', attributes: [{ value: 'M8×1.25' }, { value: expect.closeTo(20, 9) }] },
    ])
    expect(shapeAspects[0]!.candidateFaceIds).toHaveLength(4)
  })

  it.each([
    [1, 0.4],
    [6, 1.75],
    [12, 3],
    [32, 6],
    [10, 1],
  ])('radius %d with pitch %d has a display mesh', (radius, pitchMm) => {
    const stock = rod(radius, pitchMm * 8)
    const next = commitEdit(stock, { ...bossThreadEdit(stock.model, 0), pitchMm, lengthMm: pitchMm * 5 })
    for (const segments of [8, 12]) expect(tessellateNurbsBrep(next.model, segments).indices.length).toBeGreaterThan(0)
  })
})
