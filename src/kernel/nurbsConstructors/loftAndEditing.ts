import type { RationalReparameterization } from '../nurbsFoundation'
import { type NurbsCurve } from '../nurbsCurve'
import { type NurbsSurface } from '../nurbsSurface'
import { callNurbsRust } from '../geometry/nurbs'
import { validateSculptBrush, type GeometryDeformation, type GeometryBrush, type SculptBrush } from '../geometryEditing'

export const clampedLoftNurbsCurves = (
  curves: NurbsCurve[],
  parameters: number[],
  startTangent: [number, number, number],
  endTangent: [number, number, number],
): NurbsSurface =>
  callNurbsRust('surface_clamped_loft', { curves, parameters, start_tangent: startTangent, end_tangent: endTangent })
export const boundaryFillNurbsSurfaces = (boundaries: NurbsCurve[], center: [number, number, number]): NurbsSurface[] =>
  callNurbsRust('surface_boundary_fill', { boundaries, center })
export const triangularNurbsPatch = (base: NurbsCurve, sideA: NurbsCurve, sideB: NurbsCurve): NurbsSurface =>
  callNurbsRust('surface_triangular_patch', { base, side_a: sideA, side_b: sideB })
export const gordonNurbsSurface = (
  uCurves: NurbsCurve[],
  vCurves: NurbsCurve[],
  parametersU: number[],
  parametersV: number[],
): NurbsSurface =>
  callNurbsRust('surface_gordon', {
    u_curves: uCurves,
    v_curves: vCurves,
    parameters_u: parametersU,
    parameters_v: parametersV,
  })
export const closedLoftNurbsCurves = (curves: NurbsCurve[], parameters: number[]): NurbsSurface =>
  callNurbsRust('surface_closed_loft', { curves, parameters })
export const naturalLoftNurbsCurves = (
  curves: NurbsCurve[],
  parameters: number[],
  sectionMappings?: Array<RationalReparameterization | null>,
): NurbsSurface => callNurbsRust('surface_natural_loft', { curves, parameters, section_mappings: sectionMappings })
export const loftAlignedNurbsCurves = (curves: NurbsCurve[]): NurbsSurface => callNurbsRust('loft_aligned', { curves })

/** Sculpts the control polygon/net; knots and weights are untouched. */
export const sculptNurbsCurve = (curve: NurbsCurve, brush: SculptBrush): NurbsCurve => {
  validateSculptBrush(brush)
  return callNurbsRust('nurbs_sculpt_curve', { curve, brush })
}
export const sculptNurbsSurface = (surface: NurbsSurface, brush: SculptBrush): NurbsSurface => {
  validateSculptBrush(brush)
  return callNurbsRust('nurbs_sculpt_surface', { surface, brush })
}
/** Nonlinear edits affect control points, not the exact pointwise surface image. */
export const deformNurbsCurve = (curve: NurbsCurve, deformation: GeometryDeformation): NurbsCurve =>
  callNurbsRust('nurbs_deform_curve', { curve, deformation })
export const deformNurbsSurface = (surface: NurbsSurface, deformation: GeometryDeformation): NurbsSurface =>
  callNurbsRust('nurbs_deform_surface', { surface, deformation })
export const brushNurbsCurve = (curve: NurbsCurve, brush: GeometryBrush): NurbsCurve =>
  callNurbsRust('nurbs_brush_curve', { curve, brush })
export const brushNurbsSurface = (surface: NurbsSurface, brush: GeometryBrush): NurbsSurface =>
  callNurbsRust('nurbs_brush_surface', { surface, brush })

/** Homogeneous Coons patch with compatible corner weights and positive control weights; boundaries: bottom, top, left, right. */
export const coonsNurbsPatch = (boundaries: NurbsCurve[]): NurbsSurface =>
  callNurbsRust('surface_coons_patch', { boundaries })

/** Native diagnostics for one complete, untrimmed surface; not a Solid certificate. */
export interface ProfileSweepGeometryCertificate {
  certified: boolean
  scope?: 'single-untrimmed-surface'
  reason?: string
  maxCellsPerPredicate?: number
  regularity?: {
    certified: boolean
    interiorBasisC1: boolean
    cells: number
    unresolvedCells: number
    scope: 'all-original-knot-rectangles'
  }
  embedding?: {
    certified: boolean
    cells: number
    reason: string
    scope: string
    method: string
    contractionUpper?: number | null
    absoluteWinding?: number
  }
  solidTopologyCertified: false
  pairwiseFaceContactsCertified?: false
}
export interface FramedSweepResult {
  surface: NurbsSurface | null
  report: {
    geometryCertificate?: ProfileSweepGeometryCertificate
    accepted: boolean
    sampledControlDeviation: number
    budget: number
    stations: number
    sections: number
    closedPath?: boolean
    seamContinuity?: 'C0' | 'G1' | 'G2' | 'open'
    seamCertificate?: {
      certified: boolean
      order: number
      exact: boolean
      regularityCertified: boolean
      work: number
      reason: string
      scope: string
      method: string
    } | null
    continuousBound: boolean
    method: 'double-reflection-fourfold-section-refinement'
    continuousCertificate?: {
      errorUpper: number | null
      withinBudget: boolean
      cells: number
      maxCells: number
      method: string
      reason: string | null
      scope: 'matched-parameter-profile-deviation'
      regularityCertified: false
      globalEmbeddingCertified: false
      seamSmoothnessCertified: false
    }
  }
}
/** Sampled refinement diagnostic only; not a certified continuous error bound. */
export const framedSweepNurbsCurve = (
  profile: NurbsCurve,
  path: NurbsCurve,
  normal: [number, number, number],
  sections: number,
  maxDeviation: number,
): FramedSweepResult => callNurbsRust('surface_framed_sweep', { profile, path, normal, sections, maxDeviation })

export type SurfaceJetBoundary = 'uMin' | 'uMax' | 'vMin' | 'vMax'
export interface SurfaceSeamRegularity {
  certified: boolean
  unresolvedIntervals?: [number, number][]
  reason?: string
}
export interface SurfaceJetMatchResult {
  surface: NurbsSurface
  report: {
    continuityOrder: 1 | 2
    normalScale: number
    method: 'homogeneous-normalized-boundary-jets'
    regularityCertified: boolean
    referenceRegularity?: SurfaceSeamRegularity
    editedRegularity?: SurfaceSeamRegularity
    seamBasis: 'exact-affine-knot-correspondence'
    modifiedLayers: number
    accepted: boolean
    maxError: number
    errorUpper: number
    tangentialSmoothnessCertified: boolean
    reason: 'accepted' | 'unproven-regularity' | 'unproven-tangential-smoothness' | 'deviation-exceeds-budget'
    errorBounds: {
      wholeSeam: true
      normalizedParameters: true
      method: 'outward-homogeneous-jet-difference-hull'
      positionUpper: number
      firstDerivativeUpper: number
      secondDerivativeUpper: number | null
      mixedDerivativeUpper: number | null
    }
  }
}
/** Native whole-seam regularity and derivative-error gate; apply only accepted results. */
export const matchNurbsSurfaceJets = (
  reference: NurbsSurface,
  edited: NurbsSurface,
  referenceBoundary: SurfaceJetBoundary,
  editedBoundary: SurfaceJetBoundary,
  order: 1 | 2,
  scale = 1,
  reverse = false,
  maxError = 1e-6,
): SurfaceJetMatchResult =>
  callNurbsRust('surface_match_jets', {
    reference,
    edited,
    referenceBoundary,
    editedBoundary,
    order,
    scale,
    reverse,
    maxError,
  })

export interface SurfacePreparationResult {
  reference: NurbsSurface
  edited: NurbsSurface
  report: {
    accepted: boolean
    reason: 'accepted' | 'deviation-exceeds-budget' | 'unproven-parameter-normalization'
    budget: number
    referenceErrorUpper?: number
    editedErrorUpper?: number
    wholeSurface?: true
    method?: 'outward-homogeneous-Bernstein-difference'
  }
  basis: {
    degree: number
    controlCount: number
    normalizedSeam: true
    editedReversed: boolean
    referenceDomain: [number, number]
    editedDomain: [number, number]
    periodicityRemoved: { reference: boolean; edited: boolean }
  }
}
export const prepareNurbsSurfaceSeams = (
  reference: NurbsSurface,
  edited: NurbsSurface,
  referenceBoundary: SurfaceJetBoundary,
  editedBoundary: SurfaceJetBoundary,
  reverse: boolean,
  maxError: number,
  openPeriodic = false,
): SurfacePreparationResult =>
  callNurbsRust('surface_prepare_seams', {
    reference,
    edited,
    referenceBoundary,
    editedBoundary,
    reverse,
    maxError,
    openPeriodic,
  })

export interface CurveMatchResult {
  curve: NurbsCurve
  report: {
    accepted: boolean
    positionErrorUpper: number
    sineAngleUpper: number | null
    angleDegreesUpper: number | null
    maxAngleDegrees: number
    regularityCertified: boolean
    orientationCertified: boolean
    method: 'outward-endpoint-handle-wedge'
    reason: string
  }
}
export const matchNurbsCurveG1 = (
  reference: NurbsCurve,
  edited: NurbsCurve,
  referenceEnd: 'start' | 'end',
  editedEnd: 'start' | 'end',
  maxAngleDegrees = 1e-6,
): CurveMatchResult => callNurbsRust('curve_match_g1', { reference, edited, referenceEnd, editedEnd, maxAngleDegrees })

export interface CoonsBoundaryPreparation {
  curve: NurbsCurve
  report: {
    accepted: boolean
    errorUpper: number
    budget: number
    wholeCurve: true
    method: 'outward-homogeneous-Bernstein-difference'
  }
}
/** Preserve boundary parameters; return the source definition if the bound exceeds budget. */
export const prepareCoonsBoundaryWeights = (curve: NurbsCurve, maxError: number): CoonsBoundaryPreparation => {
  const result = callNurbsRust<CoonsBoundaryPreparation>('curve_prepare_coons_weights', { curve, maxError })
  return result.report.accepted ? result : { ...result, curve: structuredClone(curve) }
}
