import { readFileSync } from 'node:fs'
import { it, expect, beforeAll, vi } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { splineSelection } from '../src/app/directSplineSelection'
import { mainSolidExpectation, mainSolidResult } from '../src/kernel/mainSolidProtocol'
import { runCadWorker } from './helpers/retainedCadWorker'
import { importStepSplines, exportStepSplines, type StepSplineSet } from '../src/kernel/cadStepSplines'
import { exportSolidSplines, splineFamily } from '../src/kernel/solidStepSplines'
import { prepareSolidStepImport } from '../src/kernel/solidStepExchange'
import { compileRushFrontend } from '../src/language/rushFrontend'
import { buildOwnNurbs } from '../src/language/rushGraphNurbsKernel'
import type { DirectDocument } from '../src/app/directModeling'
import * as store from '../src/kernel/cadStepIndexedDb'

beforeAll(warmGeometryKernel)
const fixture = readFileSync('crates/cad-step/tests/fixtures/nurbs-wire-ap242.step', 'utf8')
const plane = {
  degreeU: 1,
  degreeV: 1,
  knotsU: [-2, -2, 4, 4],
  knotsV: [2, 2, 7, 7],
  weights: [
    [1, 1],
    [1, 1],
  ],
  controlPoints: [
    [
      [-2, 2, 1],
      [-2, 7, 1],
    ],
    [
      [4, 2, 1],
      [4, 7, 1],
    ],
  ],
}
const surfaceDoc: StepSplineSet = { kind: 'surfaces', surfaces: [plane] }
const part = (): DirectDocument => ({ version: 1, units: 'in', sketches: [], bodies: [] })
it('uses representation entities to identify loose splines and ignores labels, strings and comments', () => {
  expect(splineFamily(fixture)).toBe('curves')
  const body = readFileSync('tests/fixtures/step-v6/self-authored-ap242-assembly.step', 'utf8')
  expect(
    splineFamily(
      body.replace('DATA;', 'DATA; /* GEOMETRIC_CURVE_SET GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION */'),
    ),
  ).toBeNull()
  expect(
    splineFamily(
      fixture.replace(
        "GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION('Arc'",
        "SHAPE_REPRESENTATION('GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION'",
      ),
    ),
  ).toBeNull()
})
it('ties imported poles, units and directed domains to the worker family', async () => {
  const exported = await runCadWorker<'stepExport'>({
    kind: 'stepExport',
    request: { scope: 'splines', geometry: surfaceDoc, units: 'cm' },
  })
  expect(splineFamily(exported.text)).toBe('surfaces')
  const job = { kind: 'stepImportSplines', family: 'surfaces', text: exported.text } as const
  const received = await runCadWorker<'stepImportSplines'>(job)
  expect(received.report).toMatchObject({ solid: false, kind: 'surfaces', count: 1, controlPoints: 4, mmPerUnit: 10 })
  expect(received.basisWindows).toEqual([[-2, 4, 2, 7]])
  const expected = mainSolidExpectation(job)
  const valid = (x: unknown) => mainSolidResult(expected, x)
  expect(valid({ ...received, basisWindows: [[-2, 5, 2, 7]] })).toBe(false)
  expect(valid({ ...received, report: { ...received.report, controlPoints: 5 } })).toBe(false)
  expect(valid({ ...received, report: { ...received.report, solid: true } })).toBe(false)
  expect(valid(importStepSplines(fixture))).toBe(false)
  if (received.geometry.kind !== 'surfaces') throw Error('Missing patch')
  received.geometry.surfaces[0]!.weights[1]![0] = 0
  expect(valid(received)).toBe(false)
  await expect(runCadWorker<'stepImportSplines'>({ ...job, text: fixture })).rejects.toThrow(/geometry kind/i)
})
it('appends editable curves with noncolliding IDs, preserving original, source order, patches and document units', async () => {
  const save = vi.spyOn(store, 'saveProjectStepModel')
  try {
    const original = part()
    const a = await prepareSolidStepImport(fixture, original)
    expect(a.report).toMatchObject({ route: 'nurbs-splines', retained: false, kind: 'curves', count: 1, mmPerUnit: 10 })
    expect(a.document.units).toBe('in')
    const b = await prepareSolidStepImport(fixture, a.document)
    expect(b.selected).not.toBe(a.selected)
    expect(a.document.curves).toHaveLength(1)
    expect(b.document.curves).toHaveLength(2)
    b.document.curves![1]!.curve.controlPoints[0]![0] = 20
    const c = await prepareSolidStepImport(exportStepSplines(surfaceDoc).text, b.document)
    expect(c.document.surfaces).toHaveLength(1)
    expect(c.document.curves).toEqual(b.document.curves)
    const file = await exportSolidSplines(c.document, [b.selected, a.selected])
    const read = importStepSplines(file)
    expect(read.report).toMatchObject({ solid: false, count: 2, mmPerUnit: 25.4 })
    if (read.geometry.kind !== 'curves') throw Error('Expected curves')
    expect(read.geometry.curves.map(x => x.controlPoints[0]![0])).toEqual([20, 10])
    for (const ids of [[a.selected, a.selected], [c.selected, b.selected], ['missing'], []]) {
      expect(splineSelection(c.document, ids)).toBeNull()
      expect(() => exportSolidSplines(c.document, ids)).toThrow(/select/i)
    }
    expect(save).not.toHaveBeenCalled()
    expect(original).toEqual(part())
  } finally {
    save.mockRestore()
  }
})
it('refuses a late cancellation, a 129th item and a mixed-manifold file without partially amending a scene', async () => {
  const current = part()
  const revoke = new AbortController()
  await expect(prepareSolidStepImport(fixture, current, revoke.signal, () => revoke.abort())).rejects.toMatchObject({
    name: 'AbortError',
  })
  await expect(
    prepareSolidStepImport(fixture.replace('DATA;', "DATA; #999=MANIFOLD_SOLID_BREP('',#1);"), current),
  ).rejects.toThrow()
  const text = exportStepSplines({ kind: 'surfaces', surfaces: Array(129).fill(plane) }).text
  await expect(prepareSolidStepImport(text, current)).rejects.toThrow(/limit/i)
  expect(current).toEqual(part())
})
it('unwraps only a terminal display tessellation and refuses an implicit trim loss', () => {
  const g = compileRushFrontend(readFileSync('examples/rush/plane-patch.r', 'utf8'))
  const result = buildOwnNurbs(g.document, { action: 'export', format: 'step' })
  const last = g.document.nodes.at(-1)!
  expect(result.report).toMatchObject({ root_kind: 'mesh', step_source: last.input })
  const trim = {
    outer: [
      [0, 0],
      [1, 0],
      [1, 1],
      [0, 1],
    ],
    holes: [
      [
        [0.25, 0.25],
        [0.75, 0.25],
        [0.5, 0.75],
      ],
    ],
  }
  const trimmed = { ...g.document, nodes: [...g.document.nodes.slice(0, -1), { ...last, trim }] }
  expect(() => buildOwnNurbs(trimmed, { action: 'export', format: 'step' })).toThrow(/trimmed display/)
})
