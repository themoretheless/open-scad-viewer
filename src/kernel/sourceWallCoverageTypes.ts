/** Transport checks only. Original coefficient proofs remain native. */
export interface RetainedGapOptions {
  cells: number
  spans: number
  domainCells: number
  cellsPerPair: number
  spansPerPair: number
  domainCellsPerPair: number
  domainCellsPerQuery: number
  toleranceUv: number
}
export interface RetainedGapResult {
  cells: number
  spans: number
  domainCells: number
  domainQueries: number
  endpointQueries: number
  pairs: {
    faces: [number, number]
    qualified: boolean
    reason: string
    cells: number
    spans: number
    domainCells: number
    domainQueries: number
    endpointQueries: number
    outsideProducts: number
    unresolvedProducts: number[][][][]
  }[]
}
export interface MixedProductOptions extends RetainedGapOptions {
  normalSpans: number
  normalSpansPerPair: number
}
export interface MixedProductResult extends RetainedGapResult {
  normalSpans: number
  normalProducts: number
  pairs: (RetainedGapResult['pairs'][number] & { normalSpans: number; normalProducts: number })[]
}
export interface SourceWallCoverageOptions {
  mixedProducts?: MixedProductOptions
  retainedGap?: RetainedGapOptions
  minimumMm: number
  factoredNormals?: { exactWork: number; queries: number; cells: number; cellsPerPair: number }
  normalProducts?: { cells: number; cellsPerPair: number }
  adaptiveSelf?: {
    planeControls: number
    cells: number
    spans: number
    cellsPerFace: number
    spansPerFace: number
    refinement?: { cells: number; spans: number; cellsPerFace: number; spansPerFace: number }
    pole?: { exactWork: number; cells: number; spans: number; cellsPerFace: number; spansPerFace: number }
  }
  limits: {
    pairs: number
    planeControls: number
    normalSpans: number
    gapCells: number
    gapSpans: number
    maxSineSquared: number
  }
}
export interface SourceWallCoverageResult {
  mixedProducts?: MixedProductResult | null
  retainedGap?: RetainedGapResult | null
  adaptiveSelf?: {
    faces: {
      face: number
      qualified: boolean
      reason: string
      cells: number
      spans: number
      pending: number
      uncertain: number[][][] | null
      unresolvedPairs?: number[][][][]
      endpointExchangeSymmetric?: true
    }[]
    planeControls: number
    cells: number
    spans: number
    allSelfPairsQualified: boolean
    refinementCells?: number
    refinementSpans?: number
    poleExactWork?: number
    poleCells?: number
    poleSpans?: number
  } | null
  request: SourceWallCoverageOptions
  wholeWallQualified: boolean
  lowerMm: number | null
  enumerationComplete: boolean
  totalPairs: number
  pairs: { faces: [number, number]; proven: boolean; reason: string }[]
  factoredExactWork?: number
  factoredQueries?: number
  factoredProductCells?: number
  planeControls: number
  normalSpans: number
  normalProductCells?: number
  cells: number
  spans: number
  reason: string
}
