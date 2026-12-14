/** Stable public B-rep API; implementations live in their owning domains. */
export * from './brep/core'
export * from './brep/sampleLoop'
export * from './brep/miterShell'
export * from './brep/ruled'
export * from './brep/clearance'
export * from './brep/boreFinish'
export * from './brep/featureHistory'
export * from './brep/directEdit'
export * from './brep/edgeChords'
export * from './brep/ridgeCorner'
export * from '../sweep/construction/brep'
export {
  readNativeSweepPlanarCapFaces,
  createDirectMiterOwnedBody,
  readMiterAffineReplayRouting,
  type NativeDirectMiterGeometry,
  createNativeDirectMiterGeometry,
  type ProgressiveBrepSweepOptions,
  type ProgressiveAnnularFilling,
  reconstructCertifiedProgressiveStations,
  reconstructCertifiedProgressiveStationsAsync,
} from '../sweep/construction/extendedBrep'
export {
  createProgressiveBrepProfileBody as proposeProgressiveBrepProfileBody,
  streamProgressiveBrepProfileBody as streamProposedProgressiveBrepProfileBody,
  type ProgressiveBrepBody as ProposedProgressiveBrepBody,
} from '../sweep/construction/extendedBrep'
