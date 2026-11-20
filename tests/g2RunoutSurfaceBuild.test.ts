import { expect, it, vi } from 'vitest'
const native = vi.hoisted(() => vi.fn())
vi.mock('../src/kernel/geometry/nurbs', () => ({ callNurbsRust: native }))
import { buildSolidSurface, type SolidSurfaceBuildOptions } from '../src/kernel/solidSurfaceConstruction'
import type { DirectDocument } from '../src/app/directModeling'
const surface = {
  degreeU: 1,
  degreeV: 1,
  knotsU: [0, 0, 1, 1],
  knotsV: [0, 0, 1, 1],
  controlPoints: [
    [
      [0, 0, 0],
      [0, 1, 0],
    ],
    [
      [1, 0, 0],
      [1, 1, 0],
    ],
  ],
  weights: [
    [1, 1],
    [1, 1],
  ],
}
function document(): DirectDocument {
  return {
    version: 1,
    bodies: [],
    sketches: [],
    surfaces: ['a', 'b'].map(id => ({ id, name: id, surface: structuredClone(surface), segmentsU: 4, segmentsV: 4 })),
    curves: [
      {
        id: 'c',
        name: 'Boundary',
        curve: {
          degree: 1,
          knots: [0, 0, 1, 1],
          controlPoints: [
            [0, 1, 0.1],
            [1, 1, 0.1],
          ],
          weights: [1, 1],
        },
      },
    ],
  }
}
const options: SolidSurfaceBuildOptions = {
  kind: 'nurbs-runout',
  ids: ['a', 'b', 'c'],
  id: 'result',
  group: 'group-a',
  reversed: [],
  sweep: { mode: 'translation', normal: [0, 0, 1], sections: 4, maxDeviation: 0.01 },
  runout: { sourceBoundary: 'vMax', sourcePosition: 0.9, tangentLengthMm: 0.1, flipSide: false, reverse: false },
}
function receipt() {
  return {
    patches: [surface],
    report: {
      method: 'native-original-support-G2-runout/2',
      patchCount: 1,
      seamComplete: true,
      seamWithinTolerance: true,
      fieldComplete: true,
      curvatureLimitPerMm: 10,
      domainCells: 1,
      shapeCells: 1,
      maxDomainCells: 1000000,
      maxShapeCells: 1000000,
      fields: [
        {
          patch: 0,
          injectivityCertified: true,
          curvatureDecision: 'within',
          absoluteCurvatureUpper: 1,
          witnessUv: null,
          witnessCurvature: null,
          unresolvedRegion: null,
        },
      ],
      complete: true,
      withinTolerance: true,
      cells: 8,
      exactWork: 928,
      maxCells: 100000,
      maxExactWork: 1000000,
      tolerances: [1e-7, 1e-5, 1e-4],
      solidGeometryCertified: false,
      radiusLawCertified: false,
      interiorEmbeddingCertified: false,
      internalSeams: [],
      supportSeams: [0, 1].map(source => ({
        patch: 0,
        source,
        positionValidated: true,
        positionUpper: 1e-8,
        inspection: {
          decision: 'within-tolerance',
          regularityProven: true,
          cells: 4,
          branches: [],
          positionBounds: [0, 1e-8],
          orientation: 'same',
        },
      })),
    },
  }
}
// Document and transport behavior; these receipts do not qualify fixture geometry.
it('delegates spatial input and physical sizes to Rust and appends an independent surface', () => {
  const input = document(),
    before = structuredClone(input)
  native.mockReturnValue(receipt())
  const r = buildSolidSurface(input, options)
  expect(r.error).toBe('')
  expect(r.document?.surfaces).toHaveLength(3)
  expect(r.document?.surfaces?.slice(0, 2)).toEqual(before.surfaces)
  expect(r.document?.curves).toEqual(before.curves)
  expect(r.document?.surfaces?.[2]).toMatchObject({ id: 'result', group: 'group-a' })
  expect(input).toEqual(before)
  expect(native).toHaveBeenLastCalledWith(
    'brep_g2_runout_surface',
    expect.objectContaining({ targetCurve: input.curves![0].curve, sourcePosition: 0.9, tangentLengthMm: 0.1 }),
  )
})
it('keeps an unproven result diagnostic and refuses malformed or duplicate roles before native execution', () => {
  const input = document(),
    r = receipt()
  r.report.complete = false
  r.report.seamComplete = false
  r.report.seamWithinTolerance = false
  r.report.withinTolerance = false
  r.report.supportSeams = []
  native.mockReturnValue(r)
  expect(buildSolidSurface(input, options)).toMatchObject({
    document: null,
    error: 'RUNOUT_G2_UNPROVEN',
    runoutReport: { withinTolerance: false },
  })
  native.mockClear()
  expect(buildSolidSurface(input, { ...options, ids: ['a', 'a', 'c'] })).toMatchObject({
    document: null,
    error: 'RUNOUT_INPUTS',
  })
  expect(native).not.toHaveBeenCalled()
  input.curves![0].curve.controlPoints.forEach(p => p.pop())
  expect(buildSolidSurface(input, options).document).toBe(null)
  expect(native).not.toHaveBeenCalled()
})

it('preserves the document when seams pass but curvature exceeds ten', () => {
  const input = document(),
    before = structuredClone(input),
    r = receipt()
  r.report.withinTolerance = false
  r.report.fields[0].curvatureDecision = 'exceeds'
  native.mockReturnValue(r)
  expect(buildSolidSurface(input, options)).toMatchObject({
    document: null,
    error: 'RUNOUT_CURVATURE_LIMIT',
    runoutReport: { seamWithinTolerance: true },
  })
  expect(input).toEqual(before)
})
it('keeps unvisited panel fields diagnostic instead of committing their surfaces', () => {
  const input = document(),
    r = receipt()
  r.report.complete = false
  r.report.withinTolerance = false
  r.report.fieldComplete = false
  r.report.fields[0].curvatureDecision = 'unresolved'
  native.mockReturnValue(r)
  expect(buildSolidSurface(input, options)).toMatchObject({ document: null, error: 'RUNOUT_FIELD_UNPROVEN' })
})

it('validates rejected worker receipts before the interface reads diagnostic fields', async () => {
  const { mainSolidResult } = await import('../src/kernel/mainSolidProtocol/mainSolidResult')
  const r = receipt()
  r.report.withinTolerance = false
  r.report.fields[0].curvatureDecision = 'exceeds'
  r.report.fields[0].absoluteCurvatureUpper = 12
  const result = { document: null, error: 'RUNOUT_CURVATURE_LIMIT', report: null, runoutReport: r.report }
  expect(mainSolidResult({ kind: 'surfaceBuild', runoutId: 'result' }, result)).toBe(true)
  for (const mutate of [
    (v: typeof result) => Reflect.deleteProperty(v.runoutReport, 'fields'),
    (v: typeof result) => Object.assign(v.runoutReport, { method: 'native-original-support-G2-runout/1' }),
    (v: typeof result) => (v.runoutReport.fields[0]!.patch = 2),
    (v: typeof result) => Object.assign(v.runoutReport.fields[0]!, { witnessUv: [NaN, 0] }),
    (v: typeof result) => Object.assign(v.runoutReport.fields[0]!, { witnessCurvature: [12, 11] }),
    (v: typeof result) => Object.assign(v.runoutReport.fields[0]!, { witnessCurvature: [9, 12] }),
  ]) {
    const bad = structuredClone(result)
    mutate(bad)
    expect(mainSolidResult({ kind: 'surfaceBuild', runoutId: 'result' }, bad)).toBe(false)
  }
})
