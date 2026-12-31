import { expect, it } from 'vitest'
import { emptyDirectDocument } from '../src/app/directModeling'
import {
  analyzeNurbsBrep,
  displayImportedBrep,
  editBrepDirect,
  extrudeBrepPolygon,
  type NurbsBrep,
} from '../src/kernel/geometry/brep'
import { callGeometryRust } from '../src/kernel/geometry/kernel'
import { mainSolidExpectation, mainSolidResult } from '../src/kernel/mainSolidProtocol'
import { applySolidBrepTool } from '../src/kernel/solidBrepTool'
import { separateBoxSides } from './helpers/cadKernelFixtures'

/** Sides of a box, sewn together, without the last ones. */
function openBox(missing: number): NurbsBrep {
  const { model } = callGeometryRust<{ model: NurbsBrep }>('brep_sheet_compound', {
    definitions: separateBoxSides([10, 8, 6], 0).slice(0, 6 - missing),
    maxCells: 1_000_000,
  })
  return callGeometryRust<{ model: NurbsBrep }>('brep_sew_free_edges', {
    model,
    userCapMm: 1e-7,
    cumulativeCapMm: 1,
    maxCandidates: 64,
    maxPairChecks: 1_000_000,
    requireClosed: false,
    maxCells: 1_000_000,
  }).model
}

it('closes the hole of an open body with one face', () => {
  const model = openBox(1)
  const document = {
    ...emptyDirectDocument(),
    bodies: [{ id: 'box', name: 'Box', brep: model, mesh: displayImportedBrep(model) }],
  }
  const job = { kind: 'brepTool' as const, document, options: { kind: 'fillHoles' as const, id: 'box' } }
  const result = applySolidBrepTool(job.document, job.options)
  if (result.kind !== 'fillHoles') throw Error('Expected a report about holes')
  const expectation = mainSolidExpectation(job)
  expect(mainSolidResult(expectation, result)).toBe(true)
  expect(mainSolidResult(expectation, { ...result, report: { ...result.report, toleranceMm: -1 } })).toBe(false)
  expect(result.report).toMatchObject({ solid: true, closed: true, freeEdges: 0, skipped: [], notSolid: null })
  expect(result.report.filled).toMatchObject([{ sides: 4, smooth: false }])
  expect(analyzeNurbsBrep(result.document!.bodies[0]!.brep!).signedVolumeMm3).toBeCloseTo(480, 6)
  expect(document.bodies[0]!.brep.bodies).toHaveLength(0)
})

it('says why a hole stays open', () => {
  // Opposite sides: two holes of a tube, and the picked half of one outline.
  const tube = openBox(2)
  const run = (edges?: number[]) =>
    callGeometryRust<{ filled: unknown[]; skipped: { reason: string }[]; solid: boolean }>('brep_fill_holes', {
      model: tube,
      join: 'best',
      ...(edges && { edges }),
      maxCells: 1_000_000,
    })
  expect(run()).toMatchObject({ filled: [{ sides: 4 }, { sides: 4 }], skipped: [], solid: true })
  const free = callGeometryRust<{ edges: { index: number }[] }>('brep_free_edges', { model: tube, maxCells: 1_000_000 })
  const part = run([free.edges[0]!.index])
  expect(part).toMatchObject({ filled: [], solid: false })
  expect(part.skipped[0]!.reason).toContain('one closed outline')
})

it('replaces faces of a body by one that goes on smoothly', () => {
  const square = (half: number): [number, number][] => [
    [-half, -half],
    [half, -half],
    [half, half],
    [-half, half],
  ]
  const body = extrudeBrepPolygon(square(10), 0, 4, [square(3).reverse()])
  const walls = body.faces.flatMap((f, i) =>
    body.loops[f.outer]!.coedges.every(c =>
      body.edges[c.edge]!.curve.controlPoints.every(p => Math.max(Math.abs(p[0]!), Math.abs(p[1]!)) < 5),
    )
      ? [i]
      : [],
  )
  const { model, report } = editBrepDirect(body, { kind: 'reface', faceIds: walls, join: 'best' })
  expect(report).toMatchObject({ closed: true, filled: [{ smooth: true }, { smooth: true }] })
  expect(analyzeNurbsBrep(model).signedVolumeMm3).toBeCloseTo(1600, 6)
})
