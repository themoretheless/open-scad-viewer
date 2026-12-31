import { expect, it } from 'vitest'
import { emptyDirectDocument } from '../src/app/directModeling'
import { displayImportedBrep, type NurbsBrep } from '../src/kernel/geometry/brep'
import { callGeometryRust } from '../src/kernel/geometry/kernel'
import { mainSolidExpectation, mainSolidResult } from '../src/kernel/mainSolidProtocol'
import { applySolidBrepTool } from '../src/kernel/solidBrepTool'
import { separateBoxSides } from './helpers/cadKernelFixtures'

it('closes the gaps of an open body and leaves it alone when they are too wide', () => {
  const { model } = callGeometryRust<{ model: NurbsBrep }>('brep_sheet_compound', {
    definitions: separateBoxSides([10, 8, 6], 0.05),
    maxCells: 1_000_000,
  })
  const document = {
    ...emptyDirectDocument(),
    bodies: [{ id: 'sides', name: 'Sides', brep: model, mesh: displayImportedBrep(model) }],
  }
  const run = (maxGapMm: number) => {
    const job = { kind: 'brepTool' as const, document, options: { kind: 'closeGaps' as const, id: 'sides', maxGapMm } }
    const result = applySolidBrepTool(job.document, job.options)
    if (result.kind !== 'closeGaps') throw Error('Expected a gap report')
    const expectation = mainSolidExpectation(job)
    expect(mainSolidResult(expectation, result)).toBe(true)
    expect(mainSolidResult(expectation, { ...result, report: { ...result.report, sewnEdges: -1 } })).toBe(false)
    return result
  }
  expect(run(0.01)).toMatchObject({ document: null, report: { solid: false, closed: false, freeEdges: 24 } })

  const shown = applySolidBrepTool(document, { kind: 'showGaps', id: 'sides', maxGapMm: 0.1 })
  if (shown.kind !== 'showGaps') throw Error('Expected the gaps')
  expect([shown.free.length, shown.left.length, shown.report.sewnEdges]).toEqual([24, 0, 12])
  const asked = mainSolidExpectation({
    kind: 'brepTool',
    document,
    options: { kind: 'showGaps', id: 'sides', maxGapMm: 0.1 },
  })
  expect(mainSolidResult(asked, shown)).toBe(true)
  expect(mainSolidResult(asked, { ...shown, left: [[[0, 0]]] })).toBe(false)

  const closed = run(0.1)
  expect(closed.report).toMatchObject({ solid: true, closed: true, freeEdges: 0, sewnEdges: 12, skipped: [] })
  const body = closed.document!.bodies[0]!
  expect(body).toMatchObject({ id: 'sides', name: 'Sides' })
  const mass = applySolidBrepTool(closed.document!, { kind: 'mass', id: 'sides' })
  expect(mass.kind === 'mass' && mass.mass.signedVolumeMm3).toBeCloseTo(480, 6)
  expect(document.bodies[0]!.brep.bodies).toHaveLength(0)
  expect(() => run(0)).toThrow('largest gap')
})
