/** Which wall check to run: the chosen sides, a scan for thin spots, or proof over all face pairs. */
export type SourceWallCheck = 'sides' | 'scan' | 'coverage'

/** Worker options with the fixed work budgets of one wall check. */
export function sourceWallRequest(
  check: SourceWallCheck,
  groups: readonly [number[], number[]],
  minimumMm: number,
  toleranceMm: number,
) {
  if (check === 'coverage')
    return {
      wallCoverage: {
        minimumMm,
        mixedProducts: {
          cells: 100000,
          spans: 100000,
          domainCells: 1000000,
          cellsPerPair: 1024,
          spansPerPair: 4096,
          domainCellsPerPair: 10000,
          domainCellsPerQuery: 256,
          toleranceUv: 1e-8,
          normalSpans: 100000,
          normalSpansPerPair: 10000,
        },
        retainedGap: {
          cells: 100000,
          spans: 100000,
          domainCells: 1000000,
          cellsPerPair: 256,
          spansPerPair: 512,
          domainCellsPerPair: 10000,
          domainCellsPerQuery: 256,
          toleranceUv: 1e-8,
        },
        normalProducts: { cells: 50000, cellsPerPair: 128 },
        factoredNormals: { exactWork: 100000000, queries: 10000, cells: 10000, cellsPerPair: 128 },
        adaptiveSelf: {
          planeControls: 1000000,
          cells: 50000,
          spans: 100000,
          cellsPerFace: 8192,
          spansPerFace: 10000,
          refinement: { cells: 100000, spans: 100000, cellsPerFace: 100000, spansPerFace: 100000 },
          pole: {
            exactWork: 100000000,
            cells: 100000,
            spans: 100000,
            cellsPerFace: 4096,
            spansPerFace: 100000,
          },
        },
        limits: {
          pairs: 100000,
          planeControls: 1000000,
          normalSpans: 20000,
          gapCells: 100000,
          gapSpans: 100000,
          maxSineSquared: 1e-6,
        },
      },
    }
  if (check === 'scan')
    return {
      wallScan: {
        minimumMm,
        toleranceUv: 1e-7,
        grid: 3,
        maxAttempts: 256,
        limits: { cells: 10000, domainCells: 10000, normalSpans: 1000, maxSineSquared: 1e-6 },
      },
    }
  return {
    wallQualification: {
      groups: [[...groups[0]], [...groups[1]]] as [number[], number[]],
      minimumMm,
      toleranceMm,
      toleranceUv: 1e-7,
      grid: 3,
      maxAttempts: 256,
      limits: {
        gapCells: 50000,
        gapSpans: 100000,
        cells: 10000,
        domainCells: 10000,
        normalSpans: 1000,
        maxSineSquared: 1e-6,
      },
    },
  }
}
