import type { PolarProofEvidence } from './polarProofProtocol'
import type { NurbsProfileParameterization } from './sweep/certificates/nurbsSweepAudit'

export type Interval = [number, number]
export type UV = [Interval, Interval]
type Cell = [UV, UV]
export interface FaceContactLimits {
  maxPairs: number
  maxCells: number
  maxDomainCells: number
  cellsPerPair: number
  domainCellsPerPair: number
  maxBoxes: number
}
export interface FaceContactWitness {
  firstUv: UV
  secondUv: UV
  pointIntervalMm: [Interval, Interval, Interval]
  contractionUpper: number
}
export type SharedBoundaryCertificate =
  | { kind: 'planar-face'; edge: number; planarFace: number; sidedFace: number }
  | { kind: 'opposite-sides'; edge: number; faces: [number, number] }
  | {
      kind: 'exact-hull'
      faces: [number, number]
      edges: number[]
      vertex: number | null
      contactEnclosure: [Interval, Interval, Interval]
      joinedProof: JoinedContactProof | null
      polarJoin?: PolarProofEvidence | null
      sourceJoin?: SourceJoinedContactProof | null
    }
  | JoinedSourceChartProof
  | SourceVolumeBoundary
  | SameSupportPartition
  | ProjectedTrimPartition
  | ProjectedTrimNetwork
export interface ProjectedTrimNetwork {
  kind: 'projected-trim-network'
  certified: true
  faces: [number, number]
  edges: number[]
  vertices: number[]
  cells: number
  axes: [number, number]
  determinantSigns: [number, number]
}
export interface ProjectedTrimPartition {
  kind: 'projected-trim-partition'
  certified: true
  faces: [number, number]
  edge: number | null
  vertex: number | null
  cells: number
  axes: [number, number]
  determinantSigns: [number, number]
}
export interface SameSupportPartition {
  kind: 'same-support-partition'
  certified: true
  faces: [number, number]
  edge: number | null
  vertex: number | null
  cells: number
  projection: number[][]
  rowWeights: [number, number]
}
export interface JoinedSourceChartProof {
  kind: 'joined-source-charts'
  certified: true
  faces: [number, number]
  edge: number
  contactEnclosure: [Interval, Interval, Interval]
  projection: number[][]
  rowWeights: [number, number]
  profileParameterization: NurbsProfileParameterization | null
  cells: number
}
export interface SourceVolumeBoundary extends SourceVolumeSeparation {
  kind: 'source-volume-boundary'
  edge: number
}
export interface SourceVolumeSeparation {
  certified: true
  faces: [number, number]
  sourceFaces: number[]
  projection: number[][]
  cells: number
  principalMinorLower: [number, number, number]
}
export interface JoinedContactProof {
  blendFace: number
  wallFace: number
  collapsedEnd: number
  projection: number[][]
  proven: boolean
  reason: string
  cells: number
  weightedBounds: number[] | null
  dominanceMarginLower: number | null
}
export interface SourceJoinedContactProof extends Omit<JoinedContactProof, 'projection'> {
  sourceFrame: number[][]
}
export interface FaceContactPair {
  faces: [number, number]
  status: 'shared-boundary' | 'pair-disjoint' | 'interior-contact' | 'pair-unresolved' | 'periodic-trim-not-supported'
  sharedBoundary: SharedBoundaryCertificate | null
  volumeSeparation?: SourceVolumeSeparation | null
  witness: FaceContactWitness | null
  cells: number
  hullCells?: number
  sourceChartCells?: number
  domainCells: number
  unresolvedBoxes: Cell[]
  unresolvedBoxCount: number
}
export interface FaceContacts {
  method: 'interval-trimmed-face-contacts'
  scope: 'distinct-face-pairs'
  solidGeometryStatus: 'not-certified'
  totalPairs: number
  visitedPairs: number
  unvisitedPairs: number
  nextPair: [number, number] | null
  allPairsVisited: boolean
  allPairsDisjoint: boolean
  allPairsClassified: boolean
  sharedBoundaryPairCount: number
  contactPairCount: number
  disjointPairCount: number
  unresolvedPairCount: number
  unresolvedBoxCount: number
  exportedBoxCount: number
  boxesTruncated: boolean
  cells: number
  domainCells: number
  toleranceUv: number
  limits: FaceContactLimits
  pairs: FaceContactPair[]
}
