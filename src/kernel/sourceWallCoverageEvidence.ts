import type { SourceWallCoverageOptions, SourceWallCoverageResult } from './sourceWallCoverageTypes'

export const validWorkCount = (n: unknown, max: number) =>
  typeof n === 'number' && Number.isSafeInteger(n) && n >= 0 && n <= max

export function validAdaptiveSelfCoverage(
  e: SourceWallCoverageOptions,
  r: SourceWallCoverageResult,
  faces: number,
  key: (v: unknown) => string,
): boolean {
  const adaptive = r.adaptiveSelf,
    w = e.adaptiveSelf
  if (!w) {
    if (adaptive != null) return false
  } else {
    const a = adaptive,
      pole = w.pole,
      refinement = w.refinement
    if (
      !a ||
      !Array.isArray(a.faces) ||
      a.faces.length !== faces ||
      typeof a.allSelfPairsQualified !== 'boolean' ||
      !validWorkCount(a.planeControls, w.planeControls) ||
      !validWorkCount(a.cells, w.cells + (pole?.cells ?? 0) + (refinement?.cells ?? 0)) ||
      !validWorkCount(a.spans, w.spans + (pole?.spans ?? 0) + (refinement?.spans ?? 0))
    )
      return false
    for (const [counter, limit] of [
      ['poleExactWork', 'exactWork'],
      ['poleCells', 'cells'],
      ['poleSpans', 'spans'],
    ] as const)
      if (pole ? !validWorkCount(a[counter], pole[limit]) : a[counter] !== undefined && a[counter] !== 0) return false
    for (const [counter, limit] of [
      ['refinementCells', 'cells'],
      ['refinementSpans', 'spans'],
    ] as const)
      if (refinement ? !validWorkCount(a[counter], refinement[limit]) : a[counter] !== undefined && a[counter] !== 0)
        return false
    if (
      !validWorkCount(a.cells - (a.poleCells ?? 0) - (a.refinementCells ?? 0), w.cells) ||
      !validWorkCount(a.spans - (a.poleSpans ?? 0) - (a.refinementSpans ?? 0), w.spans)
    )
      return false
    let cells = 0,
      spans = 0,
      allSelf = true
    for (let i = 0; i < faces; i++) {
      const f = a.faces[i]
      if (
        !f ||
        f.face !== i ||
        typeof f.qualified !== 'boolean' ||
        !validWorkCount(f.cells, w.cellsPerFace + (pole?.cellsPerFace ?? 0) + (refinement?.cellsPerFace ?? 0)) ||
        !validWorkCount(f.spans, w.spansPerFace + (pole?.spansPerFace ?? 0) + (refinement?.spansPerFace ?? 0)) ||
        !validWorkCount(f.pending, 100001) ||
        f.qualified !== (f.pending === 0) ||
        f.qualified !== (f.uncertain === null)
      )
        return false
      const allowed = f.qualified
        ? [
            'source-self-wall-planar-excluded',
            'source-self-wall-qualified',
            ...(pole ? ['source-self-wall-pole-qualified'] : []),
            ...(refinement ? ['source-self-wall-refinement-qualified'] : []),
          ]
        : ['source-self-wall-total-work-limit', 'source-self-wall-resolution-limit', 'source-self-wall-work-limit']
      if (!allowed.includes(f.reason)) return false
      if (!f.qualified) {
        const u = f.uncertain
        if (
          !Array.isArray(u) ||
          u.length !== 2 ||
          u.some(
            d =>
              !Array.isArray(d) ||
              d.length !== 2 ||
              d.some(t => !Array.isArray(t) || t.length !== 2 || !t.every(Number.isFinite) || t[0]! > t[1]!),
          )
        )
          return false
      }
      if (f.unresolvedPairs !== undefined || f.endpointExchangeSymmetric !== undefined) {
        const pairs = f.unresolvedPairs
        if (
          f.endpointExchangeSymmetric !== true ||
          !Array.isArray(pairs) ||
          pairs.length !== f.pending ||
          pairs.some(
            u =>
              !Array.isArray(u) ||
              u.length !== 2 ||
              u.some(
                d =>
                  !Array.isArray(d) ||
                  d.length !== 2 ||
                  d.some(t => !Array.isArray(t) || t.length !== 2 || !t.every(Number.isFinite) || t[0]! > t[1]!),
              ),
          ) ||
          (pairs.length > 0 && key(pairs[pairs.length - 1]) !== key(f.uncertain))
        )
          return false
      }
      cells += f.cells
      spans += f.spans
      allSelf = allSelf && f.qualified
    }
    if (cells !== a.cells || spans !== a.spans || allSelf !== a.allSelfPairsQualified) return false
  }
  return true
}

export function validRetainedGapCoverage(
  e: SourceWallCoverageOptions,
  r: SourceWallCoverageResult,
  faces: number,
  expected: number,
): boolean {
  const retained = r.retainedGap,
    retainedWork = e.retainedGap
  if (!retainedWork) {
    if (retained != null) return false
  } else {
    if (
      !retained ||
      !Array.isArray(retained.pairs) ||
      retained.pairs.length > expected ||
      !validWorkCount(retained.cells, retainedWork.cells) ||
      !validWorkCount(retained.spans, retainedWork.spans) ||
      !validWorkCount(retained.domainCells, retainedWork.domainCells) ||
      retained.domainCells > retained.domainQueries * retainedWork.domainCellsPerQuery ||
      !validWorkCount(retained.domainQueries, 2 * retained.cells) ||
      !validWorkCount(retained.endpointQueries, 1024 * retained.domainQueries + 8 * retained.domainCells)
    )
      return false
    const main = new Map(r.pairs.map((p, i) => [p.faces.join(','), { pair: p, index: i }]))
    let previous = -1,
      cells = 0,
      spans = 0,
      domainCells = 0,
      domainQueries = 0,
      endpointQueries = 0
    const successes = new Set<string>()
    for (const p of retained.pairs) {
      if (
        !p ||
        !Array.isArray(p.faces) ||
        p.faces.length !== 2 ||
        !validWorkCount(p.faces[0], faces - 1) ||
        !validWorkCount(p.faces[1], faces - 1) ||
        p.faces[0] >= p.faces[1] ||
        typeof p.qualified !== 'boolean' ||
        !validWorkCount(p.cells, retainedWork.cellsPerPair) ||
        p.cells < 1 ||
        !validWorkCount(p.spans, retainedWork.spansPerPair) ||
        p.domainCells > p.domainQueries * retainedWork.domainCellsPerQuery ||
        !validWorkCount(p.domainCells, retainedWork.domainCellsPerPair) ||
        !validWorkCount(p.domainQueries, 2 * p.cells) ||
        !validWorkCount(p.endpointQueries, 1024 * p.domainQueries + 8 * p.domainCells) ||
        !validWorkCount(p.outsideProducts, p.cells) ||
        !Array.isArray(p.unresolvedProducts) ||
        p.unresolvedProducts.length > p.cells + 1 ||
        p.qualified !== (p.unresolvedProducts.length === 0)
      )
        return false
      const entry = main.get(p.faces.join(','))
      if (!entry || entry.index <= previous) return false
      previous = entry.index
      if (p.qualified) {
        if (
          p.reason !== 'source-retained-gap-qualified' ||
          !entry.pair.proven ||
          entry.pair.reason !== 'source-wall-retained-gap-qualified'
        )
          return false
        successes.add(p.faces.join(','))
      } else {
        if (
          !['source-retained-gap-work-limit', 'source-retained-gap-resolution-limit'].includes(p.reason) ||
          (entry.pair.proven && !(e.mixedProducts && entry.pair.reason === 'source-wall-mixed-product-qualified'))
        )
          return false
        if (
          p.unresolvedProducts.some(
            u =>
              !Array.isArray(u) ||
              u.length !== 2 ||
              u.some(
                d =>
                  !Array.isArray(d) ||
                  d.length !== 2 ||
                  d.some(t => !Array.isArray(t) || t.length !== 2 || !t.every(Number.isFinite) || t[0]! > t[1]!),
              ),
          )
        )
          return false
      }
      cells += p.cells
      spans += p.spans
      domainCells += p.domainCells
      domainQueries += p.domainQueries
      endpointQueries += p.endpointQueries
    }
    if (
      cells !== retained.cells ||
      spans !== retained.spans ||
      domainCells !== retained.domainCells ||
      domainQueries !== retained.domainQueries ||
      endpointQueries !== retained.endpointQueries
    )
      return false
    if (r.pairs.some(p => p.reason === 'source-wall-retained-gap-qualified' && !successes.has(p.faces.join(','))))
      return false
  }
  return true
}

export function validMixedProductCoverage(
  e: SourceWallCoverageOptions,
  r: SourceWallCoverageResult,
  faces: number,
  expected: number,
): boolean {
  const mixed = r.mixedProducts,
    mixedWork = e.mixedProducts
  if (!mixedWork) {
    if (mixed != null) return false
  } else {
    if (
      !mixed ||
      !Array.isArray(mixed.pairs) ||
      mixed.pairs.length > expected ||
      !validWorkCount(mixed.normalSpans, mixedWork.normalSpans) ||
      !validWorkCount(mixed.normalProducts, mixed.cells) ||
      !validWorkCount(mixed.cells, mixedWork.cells) ||
      !validWorkCount(mixed.spans, mixedWork.spans) ||
      !validWorkCount(mixed.domainCells, mixedWork.domainCells) ||
      mixed.domainCells > mixed.domainQueries * mixedWork.domainCellsPerQuery ||
      !validWorkCount(mixed.domainQueries, 2 * mixed.cells) ||
      !validWorkCount(mixed.endpointQueries, 1024 * mixed.domainQueries + 8 * mixed.domainCells)
    )
      return false
    const main = new Map(r.pairs.map((p, i) => [p.faces.join(','), { pair: p, index: i }]))
    let previous = -1,
      cells = 0,
      spans = 0,
      domainCells = 0,
      domainQueries = 0,
      endpointQueries = 0,
      normalSpans = 0,
      normalProducts = 0
    const successes = new Set<string>()
    for (const p of mixed.pairs) {
      if (
        !p ||
        !Array.isArray(p.faces) ||
        p.faces.length !== 2 ||
        !validWorkCount(p.faces[0], faces - 1) ||
        !validWorkCount(p.faces[1], faces - 1) ||
        p.faces[0] >= p.faces[1] ||
        !validWorkCount(p.normalSpans, mixedWork.normalSpansPerPair) ||
        !validWorkCount(p.normalProducts, p.cells) ||
        typeof p.qualified !== 'boolean' ||
        !validWorkCount(p.cells, mixedWork.cellsPerPair) ||
        p.cells < 1 ||
        !validWorkCount(p.spans, mixedWork.spansPerPair) ||
        p.domainCells > p.domainQueries * mixedWork.domainCellsPerQuery ||
        !validWorkCount(p.domainCells, mixedWork.domainCellsPerPair) ||
        !validWorkCount(p.domainQueries, 2 * p.cells) ||
        !validWorkCount(p.endpointQueries, 1024 * p.domainQueries + 8 * p.domainCells) ||
        !validWorkCount(p.outsideProducts, p.cells) ||
        !Array.isArray(p.unresolvedProducts) ||
        p.unresolvedProducts.length > p.cells + 1 ||
        p.qualified !== (p.unresolvedProducts.length === 0)
      )
        return false
      const entry = main.get(p.faces.join(','))
      if (!entry || entry.index <= previous) return false
      previous = entry.index
      if (p.qualified) {
        if (
          p.reason !== 'source-wall-pair-qualified' ||
          !entry.pair.proven ||
          entry.pair.reason !== 'source-wall-mixed-product-qualified'
        )
          return false
        successes.add(p.faces.join(','))
      } else {
        if (
          ![
            'source-wall-pair-work-limit',
            'source-wall-pair-resolution-limit',
            'source-wall-pair-numeric-limit',
          ].includes(p.reason) ||
          entry.pair.proven
        )
          return false
        if (
          p.unresolvedProducts.some(
            u =>
              !Array.isArray(u) ||
              u.length !== 2 ||
              u.some(
                d =>
                  !Array.isArray(d) ||
                  d.length !== 2 ||
                  d.some(t => !Array.isArray(t) || t.length !== 2 || !t.every(Number.isFinite) || t[0]! > t[1]!),
              ),
          )
        )
          return false
      }
      normalSpans += p.normalSpans
      normalProducts += p.normalProducts
      cells += p.cells
      spans += p.spans
      domainCells += p.domainCells
      domainQueries += p.domainQueries
      endpointQueries += p.endpointQueries
    }
    if (
      normalSpans !== mixed.normalSpans ||
      normalProducts !== mixed.normalProducts ||
      cells !== mixed.cells ||
      spans !== mixed.spans ||
      domainCells !== mixed.domainCells ||
      domainQueries !== mixed.domainQueries ||
      endpointQueries !== mixed.endpointQueries
    )
      return false
    if (r.pairs.some(p => p.reason === 'source-wall-mixed-product-qualified' && !successes.has(p.faces.join(','))))
      return false
  }
  return true
}
