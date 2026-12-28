import { IDBFactory } from 'fake-indexeddb'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import {
  emptyDirectDocument,
  parseDirectDocument,
  type DirectBody,
  type DirectDocument,
} from '../src/app/directModeling'
import { createDrawingSheets } from '../src/app/drawingSheets'
import { stringifyMeshJson } from '../src/exchange/meshJson'
import { cadOperation } from '../src/kernel/cadWorkbench'
import { drawingJournals, drawingThreads, undecidedDrawingThreads } from '../src/kernel/drawingThreads'
import { createBrepBox, tessellateNurbsBrep, transformNurbsBrep } from '../src/kernel/geometry/brep'
import { directHistory } from '../src/kernel/geometry/brep/directEdit'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { importedDrawingThreads } from '../src/kernel/importedThreads'
import { executeRetainedCad, type StepExportRequest } from '../src/kernel/retainedCad'
import { createSolidInstance } from '../src/kernel/solidInstances'
import { prepareSolidStepImport } from '../src/kernel/solidStepImport'
import { stepAssemblyLosses, stepBodyLosses } from '../src/kernel/stepExportLosses'
import { bodyOf, drill, threadedPlate } from './support/threadedPlate'
import { runStepPmi, suggestStepLayouts } from '../src/kernel/stepPmiDrawing'

const step = async (request: StepExportRequest) =>
  ((await executeRetainedCad({ kind: 'stepExport', request })) as { text: string }).text
const designations = (text: string) =>
  [...text.matchAll(/DESCRIPTIVE_REPRESENTATION_ITEM\('Thread','([^']*)'\)/g)].map(([, value]) => value)
const callouts = (svg: string) => [...svg.matchAll(/data-thread-callout.*?<text[^>]*>([^<]*)</g)].map(match => match[1])
const M8 = 'M8\\X2\\00D7\\X0\\1.25',
  M6 = 'M6\\X2\\00D7\\X0\\1-LH'

describe('threads named by an imported STEP file', () => {
  let original: DirectBody
  let document: DirectDocument
  beforeAll(async () => {
    vi.stubGlobal('indexedDB', new IDBFactory())
    await warmGeometryKernel()
    original = bodyOf(threadedPlate())
    const source = { ...emptyDirectDocument(), bodies: [original] }
    const [journal] = drawingJournals(source, [original])
    const text = await step({ scope: 'body', body: original, journal: journal! })
    document = (await prepareSolidStepImport(text, emptyDirectDocument())).document
  })
  afterEach(() => vi.unstubAllGlobals())
  const withBody = (change: Partial<DirectBody>): DirectDocument => ({
    ...document,
    bodies: [{ ...document.bodies[0]!, ...change }],
  })

  it('keeps them with the body, on the drawing and in the next export', async () => {
    const [body] = document.bodies
    expect(body!.directJournal).toBeUndefined()
    expect(body!.importedThreads!.map(({ designation }) => designation)).toEqual(['M8×1.25', 'M8×1.25', 'M6×1-LH'])
    // The saved document gives the same threads back.
    expect(parseDirectDocument(stringifyMeshJson(document)).bodies[0]!.importedThreads).toEqual(body!.importedThreads)

    const place = (bodies: DirectBody[], of: DirectDocument) =>
      drawingThreads(drawingJournals(of, bodies)).map(thread => ({
        designation: thread.designation,
        through: thread.through,
        lengthMm: expect.closeTo(thread.lengthMm, 9) as number,
        minorDiameterMm: expect.closeTo(thread.minorDiameterMm, 9) as number,
        axis: thread.originMm.filter((_, i) => Math.abs(thread.direction[i]!) < 0.5).map(x => expect.closeTo(x, 9)),
      }))
    expect(drawingThreads(drawingJournals(document, document.bodies))).toHaveLength(3)
    const source = { ...emptyDirectDocument(), bodies: [original] }
    const read = drawingThreads(drawingJournals(document, document.bodies)).map(thread => ({
      ...thread,
      axis: thread.originMm.filter((_, i) => Math.abs(thread.direction[i]!) < 0.5),
    }))
    expect(read).toEqual(place(source.bodies, source).map(row => expect.objectContaining(row)))
    // The blind thread starts at the face of the plate.
    expect(read[2]!.originMm[2]).toBeCloseTo(12, 9)
    expect(read[2]!.direction[2]).toBeCloseTo(-1, 9)

    const [sheet] = createDrawingSheets(document.bodies, {
      template: 'A4',
      scale: 1,
      fit: true,
      title: 'Plate',
      author: '',
      perBody: false,
      occlusion: 'brep',
      journals: drawingJournals(document, document.bodies),
    })
    expect(callouts(sheet!.svg)).toEqual(['2× M8×1.25', 'M6×1-LH depth 7'])

    const [journal] = drawingJournals(document, document.bodies)
    expect(designations(await step({ scope: 'body', body: body!, journal: journal! }))).toEqual([M8, M8, M6])
    const again = await step({ scope: 'assembly', document })
    expect(designations(again)).toEqual([M8, M8, M6])
    expect(stepAssemblyLosses(document, again).map(({ kind }) => kind)).not.toContain('thread')
  })

  it('keeps them on every copy of an assembly beyond the size of one model', async () => {
    vi.stubGlobal('indexedDB', new IDBFactory())
    const source: DirectDocument = structuredClone(document)
    const [plate] = source.bodies
    const brep = createBrepBox([0, 0, 0], [5, 5, 5])
    const box: DirectBody = { id: 'box', name: 'Box', brep, mesh: tessellateNurbsBrep(brep, 2) }
    source.bodies.push(box)
    for (let i = 1; i < 760; i++)
      source.bodies.push({
        ...(i < 3 ? plate! : box),
        id: `copy-${i}`,
        name: `Copy ${i}`,
        instance: {
          sourceId: (i < 3 ? plate! : box).id,
          matrix: [
            [1, 0, 0, (i % 30) * 100],
            [0, 1, 0, Math.floor(i / 30) * 60],
            [0, 0, 1, 0],
            [0, 0, 0, 1],
          ],
        },
      })
    const text = await step({ scope: 'assembly', document: source })
    const { report, shared, mesh } = runStepPmi({ action: 'read', text })
    expect(shared).toBe(true)
    expect(new Set(mesh!.owners).size).toBe(report.faceIds.length)
    const described = report.pmi!.shapeAspects.flatMap(aspect => aspect.candidateFaceIds)
    expect(described.length).toBeGreaterThan(0)
    expect(described.filter(id => !report.faceIds.includes(id))).toEqual([])
    const faceId = report.faceIds.find(id => !described.includes(id))!
    const copy = runStepPmi({
      action: 'annotate',
      text,
      tolerances: [{ name: 'flat', kind: 'FLATNESS_TOLERANCE', faceId, magnitudeMm: 0.02, datums: [] }],
      shared: true,
    })
    expect(copy.report.faceIds).toEqual(report.faceIds)
    expect(copy.report.pmi!.tolerances.map(t => [t.name, t.faceId, t.magnitude])).toEqual([['flat', faceId, 0.02]])
    expect(copy.report.graphIdentity).not.toBe(report.graphIdentity)
    expect(designations(copy.text!)).toEqual(designations(text))
    const layouts = suggestStepLayouts(copy.report, mesh!, 1)
    expect(layouts).toHaveLength(1)
    const framed = runStepPmi({ action: 'presentation', text: copy.text!, layouts, heightMm: 1, shared: true })
    expect(framed.report.pmi!.presentationPolylines.length).toBeGreaterThan(0)
    const large = await prepareSolidStepImport(text, emptyDirectDocument())
    expect(large.originalFile).toBe(true)
    const { bodies } = large.document
    expect(bodies.filter(body => body.instance)).toHaveLength(759)
    const own = bodies.find(body => body.importedThreads)
    expect(own!.importedThreads!.map(({ designation }) => designation)).toEqual(['M8×1.25', 'M8×1.25', 'M6×1-LH'])
    expect(
      drawingThreads(
        drawingJournals(
          large.document,
          bodies.filter(({ name }) => /^Copy [12]$/.test(name)),
        ),
      ),
    ).toHaveLength(6)
  }, 300_000)

  it('follows an edit elsewhere, a move and a linked copy', async () => {
    const [body] = document.bodies
    const brep = body!.brep!
    const edited = drill(directHistory({ action: 'create', model: brep }), 'd', 20, {
      diameterMm: 5,
      thread: { form: 'designation', diameterMm: 6, pitchMm: 1, left: false, depthMm: null },
    })
    const changed = withBody({ brep: edited.model, directJournal: edited.document })
    expect(importedDrawingThreads(changed.bodies[0]!)).toHaveLength(3)
    // Threads of the file and of the own journal go together.
    const journals = drawingJournals(changed, changed.bodies)
    expect(drawingThreads(journals)).toHaveLength(4)
    const text = await step({ scope: 'body', body: changed.bodies[0]!, journal: journals[0]! })
    expect(designations(text)).toEqual([M8, M8, M6, 'M6\\X2\\00D7\\X0\\1'])
    const moved = transformNurbsBrep(brep, [
      [1, 0, 0, 100],
      [0, 1, 0, 0],
      [0, 0, 1, 0],
      [0, 0, 0, 1],
    ])
    const threads = importedDrawingThreads(withBody({ brep: moved }).bodies[0]!)
    expect(threads.map(({ originMm }) => Math.round(originMm[0]))).toEqual([110, 130, 150])
    const copy = createSolidInstance(document, body!.id, 'copy', [
      [1, 0, 0, 0],
      [0, 1, 0, 40],
      [0, 0, 1, 0],
      [0, 0, 0, 1],
    ])
    const linked = drawingThreads(drawingJournals(copy, copy.bodies)).filter(({ bodyId }) => bodyId === 'copy')
    expect(linked.map(({ originMm }) => Math.round(originMm[1]))).toEqual([50, 50, 50])
  })

  it('drops a designation whose wall changed its size and says so before an export', async () => {
    const wide = transformNurbsBrep(document.bodies[0]!.brep!, [
      [2, 0, 0, 0],
      [0, 2, 0, 0],
      [0, 0, 2, 0],
      [0, 0, 0, 1],
    ])
    const changed = withBody({ brep: wide })
    expect(drawingThreads(drawingJournals(changed, changed.bodies))).toEqual([])
    const text = await step({ scope: 'assembly', document: changed })
    expect(designations(text)).toEqual([])
    for (const losses of [stepAssemblyLosses(changed, text), stepBodyLosses(changed, changed.bodies[0]!)])
      expect(losses.find(({ kind }) => kind === 'thread')?.names).toEqual([changed.bodies[0]!.name])
  })

  it('reads a thread on a rod, and leaves out a short one that may start from either end', async () => {
    const read = async (lengthMm: number) => {
      const rod = directHistory({
        action: 'create',
        model: { kind: 'cylinder', origin: [0, 0, 0], axis: [0, 0, 1], radius: 4, heights: [0, 30] },
      })
      const face = rod.model.faces.findIndex(({ surface }) =>
        surface.controlPoints.flat().every(point => Math.abs(point[2]! - 30) < 1e-9),
      )
      const edit = { kind: 'boss-thread', face, form: 'designation', pitchMm: 1.25, left: false, starts: 1 } as const
      const change = { type: 'append', id: 'a', edit: { ...edit, lengthMm } } as const
      const body = bodyOf(directHistory({ action: 'commit', document: rod.document, change }))
      const [journal] = drawingJournals({ ...emptyDirectDocument(), bodies: [body] }, [body])
      const text = await step({ scope: 'body', body, journal: journal! })
      vi.stubGlobal('indexedDB', new IDBFactory())
      return (await prepareSolidStepImport(text, emptyDirectDocument())).document.bodies[0]!
    }
    const [whole, short] = [await read(30), await read(12)]
    expect(importedDrawingThreads(whole)).toMatchObject([{ external: true, diameterMm: 8, spanMm: [0, 30] }])
    expect(short.importedThreads).toMatchObject([{ designation: 'M8×1.25', lengthMm: 12 }])
    expect(importedDrawingThreads(short)).toEqual([])
    // The drawing asks for the end; a copy that stands upside down is asked in its own directions.
    const half = { ...emptyDirectDocument(), bodies: [short] }
    const both = createSolidInstance(half, short.id, 'copy', [
      [1, 0, 0, 0],
      [0, -1, 0, 0],
      [0, 0, -1, 0],
      [0, 0, 0, 1],
    ])
    const journals = drawingJournals(both, both.bodies)
    const [asked, turned] = undecidedDrawingThreads(journals)
    expect(asked!.start).toMatchObject({ designation: 'M8×1.25', lengthMm: 12 })
    expect(turned!.into[2]).toBeCloseTo(-asked!.into[2], 12)
    expect(undecidedDrawingThreads(drawingJournals({ ...half, bodies: [whole] }, [whole]))).toEqual([])
    for (const sign of [1, -1]) {
      const into = asked!.start.into.map(x => x * sign) as [number, number, number]
      const chosen = journals.slice(0, 1).map(journal => ({ ...journal, starts: [{ ...asked!.start, into }] }))
      const [thread, ...more] = drawingThreads(chosen)
      expect(more).toEqual([])
      expect(thread).toMatchObject({ external: true, through: false, spanMm: [0, 12] })
      expect(thread!.direction[2]).toBeCloseTo(into[2], 12)
      expect(thread!.originMm[2]).toBeCloseTo(into[2] > 0 ? 0 : 30, 9)
    }
  })

  it('survives an alignment and goes away in a mirror image', () => {
    const [body] = document.bodies
    const options = {
      ids: [body!.id],
      sketches: [],
      axis: [1, 0, 0] as [number, number, number],
      origin: [0, 0, 0] as [number, number, number],
      ...{ amount: 1, count: 1, width: 1, height: 1, depth: 1, pitch: 1, secondary: 1, pathId: '', profileIds: [] },
    }
    const mirrored = cadOperation(document, { ...options, action: 'mirror', mode: 'replace' }).bodies[0]!
    expect(mirrored.brep).toBeDefined()
    expect(mirrored.importedThreads).toBeUndefined()
    const other = { ...structuredClone(body!), id: 'other' }
    const pair = { ...document, bodies: [body!, other] }
    const aligned = cadOperation(pair, { ...options, ids: [body!.id, 'other'], action: 'align', mode: 'min' })
    expect(aligned.bodies.map(item => importedDrawingThreads(item).length)).toEqual([3, 3])
  })

  it('reads metric designations only on walls that fit them, and refuses a malformed record', () => {
    const [body] = document.bodies
    const named = (designation: string) =>
      importedDrawingThreads({ ...body!, importedThreads: [{ ...body!.importedThreads![0]!, designation }] })
    expect(named('M8x1.25-6H')[0]).toMatchObject({ designation: 'M8x1.25-6H', diameterMm: 8 })
    expect(named('M8×Ph2.5P1.25')[0]).toMatchObject({ diameterMm: 8 })
    for (const other of ['M20×2.5', '5/16-18 UNC', 'M8', 'M8×1.25x']) expect(named(other)).toEqual([])
    expect(() => parseDirectDocument(stringifyMeshJson(withBody({ importedThreads: [] })))).toThrow(
      'Invalid imported threads.',
    )
  })
})
