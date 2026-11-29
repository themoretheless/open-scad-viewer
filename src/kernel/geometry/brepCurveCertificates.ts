import { callGeometryRust } from './kernel'
import type { NurbsCurve } from '../nurbsCurve'

export interface BrepCurveAgreementCertificate {
  version: number
  scope: 'represented-curve-affine-parameter-agreement'
  source: string
  commonSpans: number
}
export const certifyBrepCurveAgreement = (
  first: NurbsCurve,
  second: NurbsCurve,
  firstDomain: readonly [number, number],
  secondDomain: readonly [number, number],
): BrepCurveAgreementCertificate =>
  callGeometryRust('brep_curve_certify_agreement', { first, second, firstDomain, secondDomain })
export const verifyBrepCurveAgreementCertificate = (
  first: NurbsCurve,
  second: NurbsCurve,
  firstDomain: readonly [number, number],
  secondDomain: readonly [number, number],
  certificate: BrepCurveAgreementCertificate,
): { status: 'verified'; scope: 'represented-curve-affine-parameter-agreement'; commonSpans: number } =>
  callGeometryRust('brep_curve_verify_agreement_certificate', { first, second, firstDomain, secondDomain, certificate })

export interface BrepCurveProjectiveAgreementCertificate {
  version: number
  scope: 'represented-curve-projective-parameter-agreement'
  source: string
  commonSpans: number
}
export const certifyBrepCurveProjectiveAgreement = (
  first: NurbsCurve,
  second: NurbsCurve,
  firstDomain: readonly [number, number],
  secondDomain: readonly [number, number],
  parameterScale: number,
): BrepCurveProjectiveAgreementCertificate =>
  callGeometryRust('brep_curve_certify_projective_agreement', {
    first,
    second,
    firstDomain,
    secondDomain,
    parameterScale,
  })
export const verifyBrepCurveProjectiveAgreementCertificate = (
  first: NurbsCurve,
  second: NurbsCurve,
  firstDomain: readonly [number, number],
  secondDomain: readonly [number, number],
  parameterScale: number,
  certificate: BrepCurveProjectiveAgreementCertificate,
): { status: 'verified'; scope: 'represented-curve-projective-parameter-agreement'; commonSpans: number } =>
  callGeometryRust('brep_curve_verify_projective_agreement_certificate', {
    first,
    second,
    firstDomain,
    secondDomain,
    parameterScale,
    certificate,
  })
export interface BrepCurveEndpointContactCertificate {
  version: number
  scope: 'represented-endpoint-intersection-set'
  source: string
  separator: number
  commonEndpoints: number
}
export const certifyBrepCurveEndpointContacts = (
  first: NurbsCurve,
  second: NurbsCurve,
): BrepCurveEndpointContactCertificate => callGeometryRust('brep_curve_certify_endpoint_contacts', { first, second })
export const verifyBrepCurveEndpointContactsCertificate = (
  first: NurbsCurve,
  second: NurbsCurve,
  certificate: BrepCurveEndpointContactCertificate,
): { status: 'verified'; scope: 'represented-endpoint-intersection-set'; commonEndpoints: number } =>
  callGeometryRust('brep_curve_verify_endpoint_contacts_certificate', { first, second, certificate })
export interface BrepCurveOffsetCertificate {
  version: number
  scope: 'represented-normal-offset-curve-approximation'
  source: string
  parameters: number[]
  points: [number, number][]
}
/** Approximation of the parameterized normal offset of a regular curve.
 * This does not assert filled-region joins, Boolean validity or a regular solid. */
export const offsetBrepCurveCertified = (
  curve: NurbsCurve,
  distanceMm: number,
  maximumDeviationMm: number,
): {
  curves: NurbsCurve[]
  certificate: BrepCurveOffsetCertificate
  distanceMm: number
  maximumDeviationMm: number
  geometryStatus: 'bounded_approximation'
} => callGeometryRust('brep_curve_offset_certified', { curve, distanceMm, maximumDeviationMm })
export const verifyBrepCurveOffsetCertificate = (
  curve: NurbsCurve,
  distanceMm: number,
  maximumDeviationMm: number,
  certificate: BrepCurveOffsetCertificate,
): {
  status: 'verified'
  scope: 'represented-normal-offset-curve-approximation'
  segments: number
  maximumDeviationMm: number
} => callGeometryRust('brep_curve_verify_offset_certificate', { curve, distanceMm, maximumDeviationMm, certificate })

/** Algebraic correspondence witness; no supplied affine/projective map is assumed. */
export interface BrepCurveNonlinearAgreementCertificate {
  version: number
  scope: 'represented-curve-nonlinear-image-agreement'
  source: string
  axis: number
  relation: [string, string][][]
}
export const certifyBrepCurveNonlinearAgreement = (
  first: NurbsCurve,
  second: NurbsCurve,
  firstDomain: readonly [number, number],
  secondDomain: readonly [number, number],
): BrepCurveNonlinearAgreementCertificate =>
  callGeometryRust('brep_curve_certify_nonlinear_agreement', { first, second, firstDomain, secondDomain })
export const verifyBrepCurveNonlinearAgreementCertificate = (
  first: NurbsCurve,
  second: NurbsCurve,
  firstDomain: readonly [number, number],
  secondDomain: readonly [number, number],
  certificate: BrepCurveNonlinearAgreementCertificate,
): { status: 'verified'; scope: 'represented-curve-nonlinear-image-agreement'; commonSpans: number } =>
  callGeometryRust('brep_curve_verify_nonlinear_agreement_certificate', {
    first,
    second,
    firstDomain,
    secondDomain,
    certificate,
  })
export interface BrepCurveIntersectionCertificate {
  version: number
  scope: 'represented-isolated-curve-intersection-set'
  source: string
  selfPair: boolean
  monotoneAxis: number | null
  projectionParameters: number[]
  events: [number, number][]
  singularParameters: number[]
}
export const certifyBrepCurveIntersections = (
  first: NurbsCurve,
  second: NurbsCurve,
  selfPair = false,
): BrepCurveIntersectionCertificate => callGeometryRust('brep_curve_certify_intersections', { first, second, selfPair })
export const verifyBrepCurveIntersectionsCertificate = (
  first: NurbsCurve,
  second: NurbsCurve,
  certificate: BrepCurveIntersectionCertificate,
): {
  status: 'verified'
  scope: 'represented-isolated-curve-intersection-set'
  events: [number, number][]
  singularParameters: number[]
} => callGeometryRust('brep_curve_verify_intersections_certificate', { first, second, certificate })

export type BrepExactRatio = [string, string]
export type BrepParameterInterval = [number, number]
/** Complete isolated event census. The roots are exact algebraic witnesses;
 * returned binary64 intervals are outward enclosures, never exact parameters. */
export interface BrepAlgebraicIntersectionCertificate {
  version: number
  scope: 'represented-algebraic-curve-intersection-set'
  source: string
  selfPair: boolean
  maximumParameterWidth: number
  injectiveAxis: number | null
  projectionShear: number
  factors: {
    polynomial: BrepExactRatio[]
    parameterMap: BrepExactRatio[] | null
    roots: { interval: [BrepExactRatio, BrepExactRatio]; kind: 'event' | 'diagonal' | 'reverse' | 'outside' }[]
  }[]
}
export const certifyBrepAlgebraicIntersections = (
  first: NurbsCurve,
  second: NurbsCurve,
  selfPair = false,
  maximumParameterWidth = 1e-12,
): BrepAlgebraicIntersectionCertificate =>
  callGeometryRust('brep_curve_certify_algebraic_intersections', { first, second, selfPair, maximumParameterWidth })
export const verifyBrepAlgebraicIntersections = (
  first: NurbsCurve,
  second: NurbsCurve,
  certificate: BrepAlgebraicIntersectionCertificate,
): {
  status: 'verified'
  scope: 'represented-algebraic-curve-intersection-set'
  stationaryCensusComplete: boolean
  events: [BrepParameterInterval, BrepParameterInterval][]
  singularParameters: BrepParameterInterval[]
} => callGeometryRust('brep_curve_verify_algebraic_intersections_certificate', { first, second, certificate })

/** Image coverage across unequal knot partitions and nonlinear speeds. */
export interface BrepMultispanAgreementCertificate {
  version: number
  scope: 'represented-multispan-curve-image-agreement'
  source: string
  subdivisionDepth: number
  steps: {
    firstCell: number
    secondCell: number
    axis: number
    relation: BrepExactRatio[][]
    branches?: BrepBranchDecomposition
  }[]
}
export const certifyBrepMultispanAgreement = (
  first: NurbsCurve,
  second: NurbsCurve,
  firstDomain: readonly [number, number],
  secondDomain: readonly [number, number],
): BrepMultispanAgreementCertificate =>
  callGeometryRust('brep_curve_certify_multispan_agreement', { first, second, firstDomain, secondDomain })
export const verifyBrepMultispanAgreement = (
  first: NurbsCurve,
  second: NurbsCurve,
  firstDomain: readonly [number, number],
  secondDomain: readonly [number, number],
  certificate: BrepMultispanAgreementCertificate,
): { status: 'verified'; scope: 'represented-multispan-curve-image-agreement'; commonSpans: number } =>
  callGeometryRust('brep_curve_verify_multispan_agreement_certificate', {
    first,
    second,
    firstDomain,
    secondDomain,
    certificate,
  })

export interface BrepBranchDecomposition {
  dimension: 1 | 2
  projection: BrepExactRatio[]
  fiberRelation: BrepExactRatio[][]
  cuts: {
    parameter: [BrepExactRatio, BrepExactRatio]
    fibers: [BrepExactRatio, BrepExactRatio][]
    vertical: boolean
    verticalArcs: [number, number][]
    left: number[]
    right: number[]
    excludedNodes: boolean[]
  }[]
  slabs: { sample: BrepExactRatio; roots: [BrepExactRatio, BrepExactRatio][]; diagonalSide: number[] }[]
}
export interface BrepSpanIntersectionCertificate {
  version: number
  scope: 'represented-multispan-curve-intersection-components'
  source: string
  selfPair: boolean
  maximumParameterWidth: number
  pairs: {
    first: number
    second: number
    kind: 'separate' | 'stationary' | 'events' | 'range' | 'overlap' | 'locus' | 'whole-square'
    axis: number
    shear: number
    factors: BrepAlgebraicIntersectionCertificate['factors']
    relation: BrepExactRatio[][]
    branches?: BrepBranchDecomposition
  }[]
}
export interface BrepCurveOverlap {
  firstSpan: number
  secondSpan: number
  firstDomain: BrepParameterInterval
  secondDomain: BrepParameterInterval
  axis: number
  imageRange: [BrepExactRatio, BrepExactRatio]
  relation: BrepExactRatio[][]
}
export const certifyBrepSpanIntersections = (
  first: NurbsCurve,
  second: NurbsCurve,
  selfPair = false,
  maximumParameterWidth = 1e-12,
): BrepSpanIntersectionCertificate =>
  callGeometryRust('brep_curve_certify_span_intersections', { first, second, selfPair, maximumParameterWidth })
export const verifyBrepSpanIntersections = (
  first: NurbsCurve,
  second: NurbsCurve,
  certificate: BrepSpanIntersectionCertificate,
): {
  status: 'verified'
  scope: 'represented-multispan-curve-intersection-components'
  events: [BrepParameterInterval, BrepParameterInterval][]
  singularParameters: BrepParameterInterval[]
  overlaps: BrepCurveOverlap[]
  algebraicLoci: {
    firstSpan: number
    secondSpan: number
    firstDomain: BrepParameterInterval
    secondDomain: BrepParameterInterval
    wholeSquare: boolean
    diagonalExcluded: boolean
    relation: BrepExactRatio[][]
  }[]
  stationarySpans: BrepParameterInterval[]
  branchDecompositions: { firstSpan: number; secondSpan: number; decomposition: BrepBranchDecomposition }[]
  finiteEventsExhaustive: boolean
} => callGeometryRust('brep_curve_verify_span_intersections_certificate', { first, second, certificate })

/** Equality of compact curve image sets. Traversal multiplicity and orientation
 * are separate from this bidirectional real-root coverage proof. */
export interface BrepCurveImageCertificate {
  version: number
  scope: 'represented-curve-image-set-agreement'
  source: string
  forward: BrepImageCoverage[]
  backward: BrepImageCoverage[]
}
export interface BrepImageCoverage {
  relations: { targetCell: number; relation: BrepExactRatio[][] }[]
  projection: BrepExactRatio[]
  roots: [BrepExactRatio, BrepExactRatio][]
  sections: number[]
}
export const certifyBrepCurveImageAgreement = (
  first: NurbsCurve,
  second: NurbsCurve,
  firstDomain: readonly [number, number],
  secondDomain: readonly [number, number],
): BrepCurveImageCertificate =>
  callGeometryRust('brep_curve_certify_image_agreement', { first, second, firstDomain, secondDomain })
export const verifyBrepCurveImageAgreement = (
  first: NurbsCurve,
  second: NurbsCurve,
  firstDomain: readonly [number, number],
  secondDomain: readonly [number, number],
  certificate: BrepCurveImageCertificate,
): {
  status: 'verified'
  scope: 'represented-curve-image-set-agreement'
  sourceCells: [number, number]
  coverageSections: number
} =>
  callGeometryRust('brep_curve_verify_image_agreement_certificate', {
    first,
    second,
    firstDomain,
    secondDomain,
    certificate,
  })
