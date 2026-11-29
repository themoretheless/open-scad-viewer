import {
  validWorkCount as count,
  validAdaptiveSelfCoverage,
  validRetainedGapCoverage,
  validMixedProductCoverage,
} from './sourceWallCoverageEvidence'
import type { SourceWallCoverageOptions, SourceWallCoverageResult } from './sourceWallCoverageTypes'
export type {
  RetainedGapOptions,
  RetainedGapResult,
  MixedProductOptions,
  MixedProductResult,
  SourceWallCoverageOptions,
  SourceWallCoverageResult,
} from './sourceWallCoverageTypes'

export function coverageExpectation(o: SourceWallCoverageOptions): SourceWallCoverageOptions {
  if (!o || !Number.isFinite(o.minimumMm) || o.minimumMm <= 0 || !o.limits)
    throw new Error('Invalid continuous wall coverage request')
  if (
    o.normalProducts &&
    (!count(o.normalProducts.cells, 100000) ||
      o.normalProducts.cells < 1 ||
      !count(o.normalProducts.cellsPerPair, 100000) ||
      o.normalProducts.cellsPerPair < 1)
  )
    throw new Error('Invalid normal product work')
  if (o.factoredNormals)
    for (const name of ['exactWork', 'queries', 'cells', 'cellsPerPair'] as const)
      if (!count(o.factoredNormals[name], name === 'exactWork' ? 100000000 : 100000) || o.factoredNormals[name] < 1)
        throw new Error('Invalid factored normal work')
  if (o.retainedGap) {
    for (const name of [
      'cells',
      'spans',
      'domainCells',
      'cellsPerPair',
      'spansPerPair',
      'domainCellsPerPair',
      'domainCellsPerQuery',
    ] as const)
      if (!count(o.retainedGap[name], name === 'domainCells' ? 1000000 : 100000) || o.retainedGap[name] < 1)
        throw new Error('Invalid retained gap work')
    if (!Number.isFinite(o.retainedGap.toleranceUv) || o.retainedGap.toleranceUv <= 0)
      throw new Error('Invalid retained gap UV tolerance')
  }
  if (o.mixedProducts) {
    for (const name of [
      'cells',
      'spans',
      'domainCells',
      'cellsPerPair',
      'spansPerPair',
      'domainCellsPerPair',
      'domainCellsPerQuery',
      'normalSpans',
      'normalSpansPerPair',
    ] as const)
      if (!count(o.mixedProducts[name], name === 'domainCells' ? 1000000 : 100000) || o.mixedProducts[name] < 1)
        throw new Error('Invalid mixed wall work')
    if (!Number.isFinite(o.mixedProducts.toleranceUv) || o.mixedProducts.toleranceUv <= 0)
      throw new Error('Invalid mixed wall UV tolerance')
  }
  const w = o.limits
  for (const [name, max] of [
    ['pairs', 100000],
    ['planeControls', 1000000],
    ['normalSpans', 100000],
    ['gapCells', 100000],
    ['gapSpans', 100000],
  ] as const)
    if (!count(w[name], max) || w[name] < 1) throw new Error('Invalid continuous wall coverage work')
  if (!Number.isFinite(w.maxSineSquared) || w.maxSineSquared < 0 || w.maxSineSquared >= 1)
    throw new Error('Invalid continuous wall coverage angle')
  if (o.adaptiveSelf)
    for (const name of ['planeControls', 'cells', 'spans', 'cellsPerFace', 'spansPerFace'] as const)
      if (!count(o.adaptiveSelf[name], name === 'planeControls' ? 1000000 : 100000) || o.adaptiveSelf[name] < 1)
        throw new Error('Invalid adaptive self-wall work')
  if (o.adaptiveSelf?.pole)
    for (const name of ['exactWork', 'cells', 'spans', 'cellsPerFace', 'spansPerFace'] as const)
      if (!count(o.adaptiveSelf.pole[name], name === 'exactWork' ? 100000000 : 100000) || o.adaptiveSelf.pole[name] < 1)
        throw new Error('Invalid pole self-wall work')
  if (o.adaptiveSelf?.refinement)
    for (const name of ['cells', 'spans', 'cellsPerFace', 'spansPerFace'] as const)
      if (!count(o.adaptiveSelf.refinement[name], 100000) || o.adaptiveSelf.refinement[name] < 1)
        throw new Error('Invalid regular self-wall refinement work')
  return structuredClone(o)
}
export function validCoverage(
  e: SourceWallCoverageOptions | undefined,
  r: SourceWallCoverageResult | null | undefined,
  faces: number,
  key: (v: unknown) => string,
): boolean {
  if (!e) return r == null
  if (
    !r ||
    key(r.request) !== key(e) ||
    !count(faces, 4096) ||
    faces < 2 ||
    typeof r.wholeWallQualified !== 'boolean' ||
    typeof r.enumerationComplete !== 'boolean' ||
    !Array.isArray(r.pairs)
  )
    return false
  const total = (faces * (faces + 1)) / 2,
    expected = Math.min(total, e.limits.pairs)
  if (
    e.normalProducts
      ? !count(r.normalProductCells, e.normalProducts.cells)
      : r.normalProductCells !== undefined && r.normalProductCells !== 0
  )
    return false
  for (const [counter, limit] of [
    ['factoredExactWork', 'exactWork'],
    ['factoredQueries', 'queries'],
    ['factoredProductCells', 'cells'],
  ] as const)
    if (e.factoredNormals ? !count(r[counter], e.factoredNormals[limit]) : r[counter] !== undefined && r[counter] !== 0)
      return false
  if (
    r.totalPairs !== total ||
    r.pairs.length !== expected ||
    r.enumerationComplete !== (expected === total) ||
    !count(r.planeControls, e.limits.planeControls) ||
    !count(r.normalSpans, e.limits.normalSpans) ||
    !count(r.cells, e.limits.gapCells) ||
    !count(r.spans, e.limits.gapSpans)
  )
    return false
  if (!validAdaptiveSelfCoverage(e, r, faces, key)) return false
  const adaptive = r.adaptiveSelf
  let index = 0,
    all = true
  for (let a = 0; a < faces; a++)
    for (let b = a; b < faces && index < expected; b++, index++) {
      const p = r.pairs[index]
      if (
        !p ||
        !Array.isArray(p.faces) ||
        p.faces.length !== 2 ||
        p.faces[0] !== a ||
        p.faces[1] !== b ||
        typeof p.proven !== 'boolean' ||
        typeof p.reason !== 'string' ||
        !p.reason.startsWith('source-')
      )
        return false
      const allowed =
        a === b
          ? p.proven
            ? ['source-wall-planar-self-excluded', 'source-wall-curved-self-excluded', 'source-wall-self-certified']
            : ['source-wall-curved-self-unproven']
          : p.proven
            ? [
                'source-wall-coplanar-excluded',
                'source-wall-normal-pair-excluded',
                ...(e.factoredNormals ? ['source-wall-factored-normal-pair-excluded'] : []),
                'source-face-gap-qualified',
                ...(e.retainedGap ? ['source-wall-retained-gap-qualified'] : []),
                ...(e.mixedProducts ? ['source-wall-mixed-product-qualified'] : []),
              ]
            : [
                'source-wall-pair-unproven',
                'source-face-gap-work-limit',
                'source-face-gap-resolution-limit',
                'source-face-gap-chart-close',
              ]
      if (!allowed.includes(p.reason)) return false
      if (p.reason === 'source-wall-self-certified' && (!adaptive || !adaptive.faces[p.faces[0]]?.qualified))
        return false
      if (a === b && adaptive?.faces[a]?.qualified && (!p.proven || p.reason !== 'source-wall-self-certified'))
        return false
      all = all && p.proven
    }
  if (!validRetainedGapCoverage(e, r, faces, expected) || !validMixedProductCoverage(e, r, faces, expected))
    return false
  const qualified = r.enumerationComplete && all
  if (r.wholeWallQualified !== qualified) return false
  return qualified
    ? r.lowerMm === e.minimumMm && r.reason === 'source-whole-wall-lower-qualified'
    : r.lowerMm === null &&
        r.reason === (r.enumerationComplete ? 'source-wall-coverage-unproven' : 'source-wall-coverage-pair-limit')
}
