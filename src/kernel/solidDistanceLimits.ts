import type { VolumeValidityLimits } from './solidDistance'

/** Work allowed for proving that a body encloses a volume before it is measured. */
export const DEFAULT_VOLUME_VALIDITY_LIMITS: VolumeValidityLimits = {
  exactWork: 1_000_000,
  faceCells: 100_000,
  faceCellsPerPair: 1_000,
  faceDomainCells: 1_000_000,
  faceDomainCellsPerPair: 10_000,
  facePairs: 10_000,
  nestingCells: 100_000,
  nestingDomainCells: 1_000_000,
  nestingPairs: 100,
  orientationCells: 100_000,
  orientationDomainCells: 1_000_000,
  orientationSpans: 100,
  spans: 1_000,
  trimCells: 100_000,
  trimDomainCells: 1_000_000,
  trimPairs: 10_000,
}
