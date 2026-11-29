import type {
  ProgressiveOriginalFrameSmoothness,
  ProgressiveClosedPathFrameSmoothness,
  ProgressiveClosedAuthoredFrameSmoothness,
  ProgressiveClosedGuidedFrameSmoothness,
  ProgressiveRetainedDecompositionJoins,
  ProgressiveRetainedDecompositionSmoothness,
} from '../sweep/certificates/progressiveSweepApi'
import { type NurbsCurve } from '../nurbsCurve'
import { type NurbsSurface } from '../nurbsSurface'
import { callNurbsRust } from '../geometry/nurbs'
import { type AuthoredFrameRegularity } from '../nurbsAuthoredFrameRegularity'
import { type RetainedPatchRegularity } from '../nurbsRetainedPatchRegularity'
import { type FrenetFrameRegularity } from '../nurbsFrenetFrameRegularity'
import { type FixedNormalFrameRegularity } from '../nurbsFixedNormalFrameRegularity'
import { type FramedSweepResult } from './loftAndEditing'

/** Exact translation sweep; the profile frame does not rotate along the path. */
export const sweepNurbsCurve = (profile: NurbsCurve, path: NurbsCurve): NurbsSurface =>
  callNurbsRust('surface_sweep', { profile, path })
/** Fixed-axis rotation with rational conic angle parameterization, plus path translation. */
export const twistSweepNurbsCurve = (
  profile: NurbsCurve,
  path: NurbsCurve,
  origin: [number, number, number],
  axis: [number, number, number],
  startDegrees: number,
  sweepDegrees: number,
): NurbsSurface =>
  callNurbsRust('surface_twist_sweep', {
    profile,
    path,
    origin,
    axis,
    start_degrees: startDegrees,
    sweep_degrees: sweepDegrees,
  })
/** Local profile x/width interpolates the guides; transverse axes are dimensionless. */
export const twoGuideSweepNurbsCurve = (
  profile: NurbsCurve,
  guideA: NurbsCurve,
  guideB: NurbsCurve,
  width: number,
  axisY: [number, number, number],
  axisZ: [number, number, number],
): NurbsSurface =>
  callNurbsRust('surface_two_guide_sweep', {
    profile,
    guide_a: guideA,
    guide_b: guideB,
    width,
    axis_y: axisY,
    axis_z: axisZ,
  })
/** Dimensionless positive rational scale law; knots define its authored domain. */
export interface NurbsScaleLaw {
  degree: number
  knots: number[]
  values: number[]
  weights: number[]
}
/** Fixed orientation; origin is the profile scaling center in model coordinates. */
export const scaledSweepNurbsCurve = (
  profile: NurbsCurve,
  path: NurbsCurve,
  scale: NurbsScaleLaw,
  origin: [number, number, number],
): NurbsSurface =>
  callNurbsRust('brep_sweep_constructor', { operation: 'surface_scaled_sweep', profile, path, origin, scale })
/** Rust RMF transport admitted by a whole-domain deviation certificate. */
export const checkedProfileSweepNurbsSurface = (
  profile: NurbsCurve,
  path: NurbsCurve,
  scale: NurbsScaleLaw,
  normal: [number, number, number],
  sections: number,
  maxDeviation: number,
  maxCells?: number,
): FramedSweepResult =>
  callNurbsRust('brep_sweep_constructor', {
    operation: 'surface_profile_sweep',
    profile,
    path,
    scale,
    normal,
    sections,
    maxDeviation,
    ...(maxCells === undefined ? {} : { maxCells }),
  })
export interface NurbsVectorLaw {
  degree: number
  knots: number[]
  values: [number, number, number][]
  weights: number[]
}
export interface ProgressiveSweepOptions {
  axisScale?: NurbsVectorLaw | undefined
  centerLaw?: NurbsVectorLaw | undefined
  normal: [number, number, number]
  orientation?: 'rmf' | 'fixed' | 'fixed_normal' | 'frenet' | 'corrected_frenet' | undefined
  spacing?: 'parameter' | 'arc_length' | undefined
  initialSections?: number | undefined
  maxSections?: number | undefined
  maxDeviation: number
  lengthTolerance?: number | undefined
  lengthMaxCells?: number | undefined
  rmfTransportSteps?: number | undefined
  errorMaxCells?: number | undefined
  errorMaxProducts?: number | undefined
}
/** Complete orientation independent of path tangent; native reports distinguish
 * certified retained-patch error from sampled transport acceptance. */
export interface AuthoredProgressiveSweepOptions extends Omit<ProgressiveSweepOptions, 'orientation'> {
  orientation: 'authored'
  frameAxis: NurbsVectorLaw
  frameNormal: NurbsVectorLaw
  frameRegularityMaxCells?: number
}
export type ProgressiveSurfaceSweepOptions = ProgressiveSweepOptions | AuthoredProgressiveSweepOptions
/** A spatial rail controls normal direction; this does not force profile contact. */
export interface GuidedProgressiveSweepOptions extends Omit<ProgressiveSweepOptions, 'orientation'> {
  orientation?: 'rmf' | 'fixed_normal' | 'frenet' | 'corrected_frenet'
  orientationGuide: NurbsCurve
  /** Contact parameter in selected profile domain; default reference index is zero. */
  contactAnchor?: { profileIndex?: number; parameter: number }
}
export type ProgressiveGuidedSurfaceSweepOptions = ProgressiveSurfaceSweepOptions | GuidedProgressiveSweepOptions
export const sweepGuidePayload = (options: ProgressiveGuidedSurfaceSweepOptions) =>
  callNurbsRust<{ orientation_guide?: NurbsCurve; contact_profile?: number; contact_parameter?: number }>(
    'brep_sweep_law_payload',
    { kind: 'guide', options },
  )
export const sweepFrameLawPayload = (options: {
  orientation?: string | undefined
  frameAxis?: NurbsVectorLaw | undefined
  frameNormal?: NurbsVectorLaw | undefined
}) =>
  callNurbsRust<{ frame_axis?: NurbsCurve; frame_normal?: NurbsCurve }>('brep_sweep_law_payload', {
    kind: 'frame',
    options,
  })
/** Positive dimensionless axis scale and local-frame center offsets in mm. */
export const sweepAffineLawPayload = (options: Pick<ProgressiveSweepOptions, 'axisScale' | 'centerLaw'>) =>
  callNurbsRust<{ axis_scale: NurbsCurve | null; center_law: NurbsCurve | null }>('brep_sweep_law_payload', {
    kind: 'affine',
    options,
  })
export interface ProgressiveSweepReport {
  authoredFrameRegularity?: AuthoredFrameRegularity
  retainedPatchRegularity?: RetainedPatchRegularity
  sourceFrameRegularity?: FrenetFrameRegularity | FixedNormalFrameRegularity
  sourceFrameSmoothness?: ProgressiveOriginalFrameSmoothness
  closedSourceFrameSmoothnessC1?: ProgressiveClosedPathFrameSmoothness
  closedSourceFrameSmoothness?:
    | ProgressiveClosedAuthoredFrameSmoothness
    | ProgressiveClosedPathFrameSmoothness
    | ProgressiveClosedGuidedFrameSmoothness
  retainedDecompositionSmoothness?: ProgressiveRetainedDecompositionJoins
  retainedDecompositionG1Fallback?: ProgressiveRetainedDecompositionSmoothness
  accepted: boolean
  sections: number
  stations: number
  continuousErrorUpper: number | null
  /** Maximum of certified profiles; does not certify unresolved profiles. */
  knownProfileErrorUpper: number | null
  /** Original stored end contours; excludes decomposition, correction and filled caps. */
  originalSectionEndpointErrorUpper?: number | null
  /** Retained end contours including decomposition; excludes correction/filled caps. */
  endpointContourErrorUpper?: [number, number] | null
  errorCertificateCells: number
  decompositionProducts: number
  errorCertificateReason: string | null
  continuousErrorScope: 'retained-patches-relative-to-original-profile-transport'
  sampledControlDeviation: number
  budget: number
  closedPath: boolean
  lengthResidualUpper: number | null
  continuousBound: boolean
  roundingCertified: boolean
  seamContinuity: 'C0' | 'open'
  method: 'progressive-fourfold-section-refinement'
}
/** Attach a separate whole-law Rust premise without changing native admission. */
export interface ProgressiveSweepResult {
  patches: NurbsSurface[] | null
  report: ProgressiveSweepReport
  levels: ProgressiveSweepReport[]
}
/** Simultaneous scale/twist; twist values use degrees, normalized traversal. */
export const progressiveSweepNurbsPatches = (
  profile: NurbsCurve,
  path: NurbsCurve,
  scale: NurbsScaleLaw,
  twist: NurbsScaleLaw,
  options: ProgressiveGuidedSurfaceSweepOptions,
): ProgressiveSweepResult =>
  callNurbsRust('brep_sweep_constructor', {
    operation: 'surface_progressive_sweep',
    profile,
    path,
    scale,
    twist,
    options,
  })
export interface ProgressiveMultiSweepResult extends ProgressiveSweepResult {
  profilePatchRanges: [number, number][] | null
}
/** Shared stations/budget for ordered curves; preserves boundaries, without sewing or caps. */
export const progressiveSweepNurbsProfiles = (
  profiles: NurbsCurve[],
  path: NurbsCurve,
  scale: NurbsScaleLaw,
  twist: NurbsScaleLaw,
  options: ProgressiveGuidedSurfaceSweepOptions,
): ProgressiveMultiSweepResult =>
  callNurbsRust('brep_sweep_constructor', {
    operation: 'surface_progressive_sweep_profiles',
    profiles,
    path,
    scale,
    twist,
    options,
  })
export interface ProgressiveSweepPreview<R = ProgressiveSweepReport | ProgressiveMiterReport> {
  preview: true
  patches: NurbsSurface[]
  profilePatchRanges: [number, number][]
  report: R
}
/** One preview level; unaccepted patches are not construction results. */
export const previewProgressiveNurbsProfiles = (
  profiles: NurbsCurve[],
  path: NurbsCurve,
  scale: NurbsScaleLaw,
  twist: NurbsScaleLaw,
  options: ProgressiveGuidedSurfaceSweepOptions,
  sections: number,
): ProgressiveSweepPreview<ProgressiveSweepReport> =>
  callNurbsRust('brep_sweep_constructor', {
    operation: 'surface_progressive_sweep_level',
    preview_sections: sections,
    profiles,
    path,
    scale,
    twist,
    options,
  })
export interface ProgressiveSweepStreamOptions {
  /** Worker cancellation state, sampled at the same boundaries as signal. */
  shouldAbort?: (() => boolean) | undefined
  signal?: AbortSignal | undefined
}
/** With authored frames and a guide, frameAxis defines the axis and the projected guide defines the normal. */
export interface ProgressiveMiterOptions {
  orientationGuide?: NurbsCurve | undefined
  frameAxis?: NurbsVectorLaw | undefined
  frameNormal?: NurbsVectorLaw | undefined
  axisScale?: NurbsVectorLaw | undefined
  centerLaw?: NurbsVectorLaw | undefined
  capDomainBudgets?: { tolerance: number; maxPairs: number; maxCells: number; maxExactWork: number } | undefined
  retainedDecompositionBudgets?: { maxProducts: number; maxFaces: number } | undefined
  capProjectionBudgets?: { maxCells: number; maxExactWork: number } | undefined
  circleCorrection?: { quantum: number; tolerance: number; maxWork: number } | undefined
  capCorrection?:
    { quantum: number; tolerance: number; maxWork: number; authoredFrame?: boolean | undefined } | undefined
  capWallMaxWalls?: number | undefined
  contourAuditBudgets?: { tolerance: number; maxPairs: number; maxCells: number } | undefined
  retainedWallMaxInjectivityCells?: number | undefined
  capPairAuditBudgets?: Omit<import('../nurbsSweepAudit').SweepWallAuditOptions, 'sharedBoundaries'> | undefined
  embeddingBudgets?: import('../nurbsSweepEmbedding').SweepEmbeddingBudgets | undefined
  volumeBudgets?: import('../nurbsSweepEmbedding').SweepVolumeBudgets | undefined
  wallAuditBudgets?: Omit<import('../nurbsSweepAudit').SweepWallAuditOptions, 'sharedBoundaries'> | undefined
  normal: [number, number, number]
  closed?: boolean | undefined
  miterLimit?: number | undefined
  initialSteps?: number | undefined
  maxSteps?: number | undefined
  maxDeviation: number
}
export interface ProgressiveMiterReport {
  accepted: boolean
  profileRegularityCertified: boolean
  wallRegularityCertified: boolean | null
  regularityCells: number
  unresolvedWallPatches: [number, number][]
  certifiedErrorUpper: number | null
  endpointContourErrorUpper: [number, number] | null
  errorCertificateCells: number
  errorCertificateReason: string | null
  phaseResolved: boolean
  frameTransportCertified: boolean
  frameTransportReason: string | null
  continuousErrorUpper: number
  affineLawsApplied: boolean
  authoredFramesApplied: boolean
  orientationGuideApplied: boolean
  continuousErrorMethod:
    | 'interval-authored-axis-guide-frame-interpolation'
    | 'rational-law-derivative-interpolation-real-arithmetic'
    | 'interval-affine-law-interpolation'
    | 'interval-authored-frame-interpolation'
    | 'interval-guide-frame-interpolation'
  steps: number
  sections: number
  stations: number
  sampledControlDeviation: number
  budget: number
  closedPath: boolean
  holonomyCorrectionRadians: number
  continuousBound: false
  roundingCertified: false
  seamContinuity: 'C0' | 'open'
  method: 'progressive-miter-fourfold-section-refinement'
}
export interface ProgressiveMiterResult {
  sections: NurbsCurve[][] | null
  levels: ProgressiveMiterReport[]
  report: ProgressiveMiterReport
}
export interface ProgressiveMiterPreview {
  preview: true
  sections: NurbsCurve[][]
  report: ProgressiveMiterReport
}
export const progressiveMiterPayload = (
  profiles: NurbsCurve[],
  points: [number, number, number][],
  scale: NurbsScaleLaw,
  twist: NurbsScaleLaw,
  options: ProgressiveMiterOptions,
) => ({ profiles, points, scale, twist, options })
/** Miter stations are retained at every level; laws and holonomy use normalized polyline length. Twist values are degrees. */
export const progressiveMiterNurbsProfiles = (
  profiles: NurbsCurve[],
  points: [number, number, number][],
  scale: NurbsScaleLaw,
  twist: NurbsScaleLaw,
  options: ProgressiveMiterOptions,
): ProgressiveMiterResult =>
  callNurbsRust('brep_sweep_constructor', {
    operation: 'curve_progressive_miter',
    ...progressiveMiterPayload(profiles, points, scale, twist, options),
  })
export const previewProgressiveMiterNurbsProfiles = (
  profiles: NurbsCurve[],
  points: [number, number, number][],
  scale: NurbsScaleLaw,
  twist: NurbsScaleLaw,
  options: ProgressiveMiterOptions,
  steps: number,
): ProgressiveMiterPreview =>
  callNurbsRust('brep_sweep_constructor', {
    operation: 'curve_progressive_miter_level',
    ...progressiveMiterPayload(profiles, points, scale, twist, options),
    preview_steps: steps,
  })
/** Geometric prerequisite only: material ownership and boundary pairing are separate. */
export interface ProgressiveMiterCapProjection {
  normalDots: [[number, number], [number, number]] | null
  reversesOrientation: [boolean, boolean] | null
  cells: number
  exactWork: number
  reason: string | null
  method: 'original-endpoint-plane-projection'
  continuousBound: false
}
export interface ProgressiveMiterCapParallelism {
  parallel: [boolean, boolean] | null
  cells: number
  exactWork: number
  reason: string | null
  method: 'original-endpoint-plane-parallelism'
  continuousBound: false
}
export interface ProgressiveMiterIdealCapDomains {
  idealCapDomainsCertified: boolean
  localDomainCertified: boolean
  sourcePlaneAxis: number | null
  endpointNormals:
    | [[[number, number], [number, number], [number, number]], [[number, number], [number, number], [number, number]]]
    | null
  cells: number
  pairs: number
  exactWork: number
  reason: string | null
  method: 'original-profile-endpoint-material-domains'
  continuousBound: false
}
