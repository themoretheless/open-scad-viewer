import { callGeometryRust } from '../kernel'
import type { Vec3 } from '../math3d'
import type { NurbsSurface } from '../../nurbsSurface'
import type { NurbsBrep } from './core'
import type { BoreOperand } from './boreFinish'

export type DirectStock =
  | BoreOperand
  | { kind: 'block'; min: Vec3; max: Vec3 }
  | { kind: 'torus'; major: number; minor: number; center: Vec3; axis: Vec3 }
  | { kind: 'sphere'; center: Vec3; radius: number; poleCharts?: boolean }
  | { kind: 'cylinder'; origin: Vec3; axis: Vec3; radius: number; heights: [number, number] }
  | { kind: 'frustum'; origin: Vec3; axis: Vec3; bottomRadius: number; topRadius: number; height: number }
  | { kind: 'cone'; apex: Vec3; axis: Vec3; radius: number; height: number }

export type DirectReplacement =
  | { kind: 'cap'; pointMm: Vec3 }
  | { kind: 'frustum'; radiiMm: [number, number] }
  | { kind: 'sphere'; radiusMm: number }
  | { kind: 'tube'; outerMm: number; innerMm: number }
  | { kind: 'torus'; majorMm: number; minorMm: number }
  | { kind: 'surface'; surface: NurbsSurface }

export type RecognizedKind = 'fillet' | 'pocket' | 'hole'
export interface RecognizedFeature {
  kind: RecognizedKind
  faces: number[]
  faceIds: string[]
  size: {
    diameterMm?: number
    radiusMinMm?: number
    radiusMaxMm?: number
    depthMm?: number
    floorAreaMm2?: number
    type?: string
    [key: string]: unknown
  }
}

/** Bernstein coefficients are ordered along the stored edge, from vertex 0 to vertex 1. */
export type PrismFinish<Ref extends number | string = number | string> =
  | { kind: 'round'; edge: Ref; radiiMm: number[] }
  | { kind: 'chamfer' | 'g2' | 'g3'; edge: Ref; face: Ref; firstMm: number[]; otherMm: number[] }

export interface PrismRail {
  edgeId: string
  contacts: [string, string]
  faceId: string
  continuity: 0 | 1 | 2 | 3
  removedMm3: number
}

/** An internal metric thread. A designation leaves the drilled wall as it is; a modeled thread replaces it.
 * Below a modeled thread the hole has its minor diameter. */
export interface HoleThread {
  form: 'designation' | 'modeled'
  /** Nominal diameter, the widest one of the thread. */
  diameterMm: number
  pitchMm: number
  left: boolean
  /** Helices side by side, up to 8; one when missing. The thread advances by `starts` pitches in a turn. */
  starts?: number
  /** From the face, head included. Null threads the whole length of the hole. */
  depthMm: number | null
  /** Length below the depth in which modeled turns run out to the plain wall. */
  runOutMm?: number
}
export interface HoleThreadReport {
  designation: string
  modeled: boolean
  lengthMm: number
  turns: number
  minorDiameterMm: number
  /** Lower bound of the material around the nominal cylinder of a hole. */
  minRemainingMm?: number
  /** The thread is on a boss, whose diameter is the nominal one. */
  external?: true
  diameterMm?: number
  /** Distance of the modeled walls from the ideal ones. */
  errorUpperMm: number | null
  /** Center of the hole on its face. */
  originMm: Vec3
  /** Unit direction from the face into the body. */
  direction: Vec3
  /** Start and end of the thread along that direction. */
  spanMm: [number, number]
  /** Depth at which the countersink reaches the core of the hole, or the chamfer the nominal diameter of the
   * boss, and the radius of the narrow end of that cone. */
  leadInMm?: [number, number]
  /** Length of the plain hole below a modeled thread that ends inside it. */
  coreMm?: number
  /** Length beyond the thread in which its turns run out. */
  runOutMm?: number
  /** In a journal: later steps left the hole in the body, and its placement keeps the size. */
  present?: boolean
  /** In a journal: faces of the final body that the thread is cut in. */
  faces?: number[]
}
/** A hole square to a planar face. The center is projected on the face. A through hole ignores its depth
 * and point; sizes of an unused head are kept so that a later revision can switch it back on. */
export interface DrilledHoleEdit<Ref extends string | number = string | number> {
  kind: 'hole'
  face: Ref
  centerMm: Vec3
  diameterMm: number
  through: boolean
  depthMm: number
  head: 'none' | 'counterbore' | 'countersink'
  headDiameterMm: number
  headDepthMm: number
  headAngleDeg: number
  /** 180 leaves a flat bottom. */
  pointAngleDeg: number
  thread?: HoleThread
}

/** An external thread on a cylindrical boss, from its round free end. The nominal diameter
 * is the one of the boss. A part of the boss below modeled turns stays plain. */
export interface BossThreadEdit<Ref extends string | number = string | number> {
  kind: 'boss-thread'
  face: Ref
  /** Missing in steps saved before designated threads: their turns are modeled. */
  form?: HoleThread['form']
  pitchMm: number
  left: boolean
  starts: number
  lengthMm: number
  /** Chamfer of 45 degrees on the free end, from the nominal diameter; for modeled turns. */
  chamferMm?: number
  /** Length beyond the thread in which modeled turns run out to the shank. */
  runOutMm?: number
}

/** Indices are accepted for a fresh selection. Saved edits use topology IDs. */
export type DirectOperation<Ref extends string | number = string | number> =
  | { kind: 'recognize' }
  | { kind: 'defeature'; holes: boolean; pockets: boolean; fillets: boolean; dryRun: boolean }
  | { kind: 'remove'; feature: RecognizedKind; faceIds: string[] }
  /** Two vertices for every cut, on the outer wire or on holes. */
  | { kind: 'split-face'; face: Ref; vertices: Ref[] }
  | { kind: 'join-faces'; edge: Ref }
  | { kind: 'merge-grid'; faceIds: Ref[] }
  /** Faces give way to one new face for every hole that they leave. */
  | { kind: 'reface'; faceIds: Ref[]; join: FillJoin }
  /** Give rounds of the body another radius. Zero leaves sharp edges. Connected rounds, joined through balls in
   * corners, change too; otherwise they keep their radius. */
  | { kind: 'resize-round'; faceIds: Ref[]; radiusMm: number; connected: boolean }
  | { kind: 'split-edge'; edge: Ref; parameter: number }
  | { kind: 'join-edges'; edge: Ref; vertex: Ref }
  | {
      kind: 'lighten'
      axis: 'x' | 'y' | 'z'
      pattern: 'web' | 'grid' | 'isogrid' | 'honeycomb' | 'triangles'
      cellMm: number
      ribMm: number
      rimMm: number
      bottomMm: number
      topMm: number
      lineWidthMm: number
      perimeters: number
      seed: number
      jitter: number
    }
  | {
      kind: 'tooth'
      gear: Extract<BoreOperand, { kind: 'gear' }>
      sector: number
      flank: 0 | 1
      pole: number
      offsetMm: [number, number]
      preserveTangents: boolean
    }
  | DrilledHoleEdit<Ref>
  | BossThreadEdit<Ref>
  | { kind: 'blend'; edges: PrismFinish<Ref>[] }
  | { kind: 'fillet'; edge: Ref; radiusMm: number }
  | { kind: 'chamfer'; edge: Ref; distanceMm: number }
  | { kind: 'move'; face: Ref; vectorMm: Vec3; scope: 'plane' | 'carrier' }
  | { kind: 'offset'; face: Ref; distanceMm: number; scope: 'strict' | 'local' | 'carrier' }
  | {
      kind: 'rechart'
      face: Ref
      uRange: [number, number]
      vRange: [number, number]
      transpose: boolean
      requireExactUv: boolean
    }
  | { kind: 'replace'; face: Ref; target: DirectReplacement }
  | { kind: 'tweak'; face: Ref; origin: Vec3; axis: Vec3; angleDeg: number }
  | {
      kind: 'canonicalize'
      toleranceMm: number
      areaDeltaCapMm2: number
      maxCandidates: number
      maxAgreementCells: number
    }
  | { kind: 'snap'; face: Ref; toleranceMm: number }
  | {
      kind: 'simplify'
      planes: boolean
      cylinders: boolean
      cones: boolean
      toleranceMm: number
      maxRelativeVolumeDelta: number
      maxReplacements: number
    }
  | { kind: 'delete'; face: Ref; strategy: 'auto' | 'cap' | 'extend' | 'patch' }

export type FillJoin = 'best' | 'smooth' | 'sharp'
export interface FilledHole {
  faceId: string
  sides: number
  smooth: boolean
  /** Largest distance from the edges of the hole. */
  offMm: number
  /** Largest angle to a neighbour of a smooth face. */
  angleDeg?: number | null
}

export interface DirectReport {
  filled?: FilledHole[]
  /** Edges with a changed radius, and those rounded anew as they were. */
  roundedEdges?: number
  keptEdges?: number
  toleranceMm?: number
  sourceFaces: number
  resultFaces: number
  closed: boolean
  edgeId?: string
  capability?: string
  mergedFaceIds?: string[]
  checkedSeams?: number
  insertedKnots?: number
  maxJetGapMm?: number
  workUsed?: number
  bottomEdgeId?: string
  controlBeforeMm?: [number, number]
  controlAfterMm?: [number, number]
  tangentControlsPreserved?: boolean
  piecesPerSector?: number
  residualBytesBefore?: number
  residualBytesAfter?: number
  winding?: number[]
  radialRangesMm?: [number, number][]
  nominalInvoluteCertified?: false
  rails?: PrismRail[]
  degree?: number
  minRemainingMm?: number
  cutCount?: number
  skipped?: number | { faceId: string; code: string; message: string }[]
  converted?: number
  roundedUvPoles?: number | null
  recomputedPcurves?: number
  correspondences?: { edge: number; exact: boolean; agreementCells: number; maxResidualMm: number }[]
  through?: boolean
  closedCavities?: number
  depthMm?: number
  capFaceIds?: [string, string]
  addedAreaMm2?: number
  removedMm3?: number
  thread?: HoleThreadReport
  faceId?: string
  vertexId?: string
  edge?: number
  vertex?: number
  childIds?: string[]
  children?: [number, number]
  holeCounts?: number[]
  carrier?: string
  supportErrorMm?: number
  shiftMm?: Vec3
  newRadiiMm?: number[]
  oldRadiiMm?: number[]
  drivenFaceIds?: string[]
  adjacentFaceIds?: string[]
  removedFaceIds?: string[]
  features?: RecognizedFeature[]
  removedFeatures?: Omit<RecognizedFeature, 'faces'>[]
  volumeBeforeMm3?: number
  volumeAfterMm3?: number
  changedZones?: { featureIndices: number[]; sourceFaceIds: string[]; resultFaceIds: string[] }[]
  [key: string]: unknown
}

export interface ReboundStep {
  id: string
  edit: DirectOperation<string>
}
export type DirectChange<Ref extends string | number = string | number> =
  | { type: 'append'; id: string; edit: DirectOperation<Ref>; dependsOn?: string[] }
  /** The kernel adds `dependents`: later steps moved to the new names of the faces and edges they start from. */
  | { type: 'revise'; id: string; edit: DirectOperation<string>; dependents?: ReboundStep[] }
  | { type: 'suppress'; id: string; suppressed: boolean }
  | { type: 'remove'; id: string }
  | { type: 'reorder'; id: string; index: number }

export interface DirectDocument {
  format: 'direct-brep/1'
  root: string
  source: DirectStock | { kind: 'placed'; stock: DirectStock; matrix: number[][] }
  cursor: number
  events: { change: DirectChange<string>; digest: string; resultHash: string }[]
}
export interface DirectStep {
  id: string
  dependsOn: string[]
  edit: DirectOperation<string>
  suppressed: boolean
  dangling: boolean
  allowed: [number, number]
  report: DirectReport | null
}
export interface DirectState {
  document: DirectDocument
  model: NurbsBrep
  resultHash: string
  steps: DirectStep[]
}
export type DirectTransition =
  | { action: 'commit'; change: DirectChange }
  | { action: 'checkout'; cursor: number }
  | { action: 'replay' | 'undo' | 'redo' }
export type DirectRequest =
  | { action: 'create'; model: DirectStock }
  | { action: 'place'; matrix: number[][]; document: DirectDocument; current?: NurbsBrep }
  | ({ document: DirectDocument; current?: NurbsBrep } & DirectTransition)

/** A one-off operation, including recognition and a dry run that leaves the model unchanged. */
export function editBrepDirect(
  model: DirectStock,
  edit: DirectOperation,
): { model: NurbsBrep; edit: DirectOperation<string>; report: DirectReport } {
  return callGeometryRust('brep_direct_edit', { model, edit })
}

/** Replay a journal on its unmodified stock and compare the rebuilt body with current, if supplied. */
export function directHistory(request: DirectRequest): DirectState {
  return callGeometryRust('brep_direct_history', request)
}
