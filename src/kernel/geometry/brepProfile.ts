import type { BrepExactRatio } from './brepCurveCertificates'
import { callGeometryRust } from './kernel'
import type { NurbsCurve } from '../nurbsCurve'

export type BrepProfileFillRule = 'material-left' | 'even-odd'
export type BrepProfileBooleanOperation = 'union' | 'intersection' | 'difference' | 'xor'
/** Retained positive-weight rational Bézier region; empty material has loops=[] and areaMm2=0. */
export interface BrepProfile {
  kind: 'brep-profile'
  loops: NurbsCurve[][]
  areaMm2: number
  /** Outward integration enclosure for admitted general NURBS. */
  areaIntervalMm2?: [number, number]
  toleranceMm: number
  geometryStatus: 'numerical_uncertified' | 'bounded_approximation'
  minkowskiCertificate?: BrepMinkowskiCertificate
  maximumSourceDeviationMm?: number
  regionStatus?: 'inclusion_verified'
}

/** Results of slow checks. A document checks the same general curves again on each edit; the check depends on nothing else. */
const slowChecks = new Map<string, string>()
const SLOW_CHECK_MS = 20
const SLOW_CHECK_LIMIT = 32
const checkKey = (loops: NurbsCurve[][], fillRule: BrepProfileFillRule, toleranceMm: number) =>
  JSON.stringify([fillRule, toleranceMm, loops])
function keepSlowCheck(key: () => string, since: number, profile: BrepProfile): BrepProfile {
  if (performance.now() - since < SLOW_CHECK_MS) return profile
  if (slowChecks.size >= SLOW_CHECK_LIMIT) slowChecks.delete(slowChecks.keys().next().value!)
  slowChecks.set(key(), JSON.stringify(profile))
  return profile
}

/** Material-left input is checked as authored. Even-odd input reverses rings
 * according to complete analytic nesting; crossing/ambiguous rings are refused. */
export function validateBrepProfile(
  loops: NurbsCurve[][],
  fillRule: BrepProfileFillRule = 'material-left',
  toleranceMm = 1e-7,
): BrepProfile {
  const key = slowChecks.size ? checkKey(loops, fillRule, toleranceMm) : undefined,
    known = key && slowChecks.get(key)
  if (known) return JSON.parse(known) as BrepProfile
  const since = performance.now()
  return keepSlowCheck(
    () => key ?? checkKey(loops, fillRule, toleranceMm),
    since,
    callGeometryRust<BrepProfile>('brep_profile_validate', { loops, fillRule, toleranceMm }),
  )
}

/** Retains source NURBS trims; native geometry supplies every boundary decision. */
export function booleanBrepProfiles(
  a: BrepProfile,
  b: BrepProfile,
  operation: BrepProfileBooleanOperation,
  toleranceMm = Math.max(a.toleranceMm, b.toleranceMm),
): BrepProfile {
  return callGeometryRust('brep_profile_boolean', { a: a.loops, b: b.loops, operation, toleranceMm })
}

/** Signed Green area of one connected line/circular-arc loop, without a mesh. */
export function signedAreaBrepProfileLoop(loop: NurbsCurve[], toleranceMm = 1e-7): number {
  return callGeometryRust('brep_profile_signed_area', { loop, toleranceMm })
}

export type AuthoredBrepProfile =
  | { kind: 'circle'; radius: number }
  | { kind: 'rectangle'; size: readonly number[]; center: boolean }
  | { kind: 'polygon'; rings: readonly (readonly (readonly number[])[])[] }
export const authorBrepProfile = (definition: AuthoredBrepProfile): BrepProfile =>
  callGeometryRust('brep_profile_author', definition)

export function transformBrepProfile(profile: BrepProfile, matrix: readonly number[]): BrepProfile {
  const since = performance.now(),
    { loops, toleranceMm } = profile,
    result = callGeometryRust<BrepProfile>('brep_profile_transform', { loops, matrix, toleranceMm })
  // The kernel has checked the moved curves the same way.
  return keepSlowCheck(() => checkKey(result.loops, 'material-left', toleranceMm), since, result)
}

/** Replaces the corner after curve `preceding` of a loop by an exact tangent arc. */
export const roundBrepProfileCorner = (
  { loops, toleranceMm }: BrepProfile,
  corner: { loop: number; preceding: number },
  radius: number,
): BrepProfile =>
  callGeometryRust<BrepProfile>('brep_profile_round_corner', {
    loops,
    loop: corner.loop,
    preceding: corner.preceding,
    radius,
    toleranceMm,
  })

/** Round Euclidean region offset. Line/circle inputs retain their analytic route;
 * general curves stay smooth next to a certified polygon, or become that polygon
 * where a part of the boundary disappears. */
export const offsetBrepProfile = (
  profile: BrepProfile,
  distance: number,
  maximumSourceDeviationMm = 0.02,
): BrepProfile =>
  callGeometryRust('brep_profile_offset', {
    loops: profile.loops,
    distance,
    maximumSourceDeviationMm,
    toleranceMm: profile.toleranceMm,
  })

/** Split resolved self-intersections with even-odd fill, retaining source trims. */
export const normalizeBrepProfile = (loops: NurbsCurve[][], toleranceMm = 1e-7): BrepProfile =>
  callGeometryRust('brep_profile_normalize', { loops, toleranceMm })

/** Portable proof witnesses. Rust verifies topology of these exact stored bits;
 * area, construction history and solid validity are separate claims. */
export interface BrepProfileCertificate {
  version: number
  scope: 'represented-profile-topology'
  source: string
  subdivisionDepth: number
  monotoneAxes: number[]
  separatingNormals: number[]
  orientation: number[]
  orientationDepth: number | null
  nestingDepth: number[]
}
export const certifyBrepProfile = (profile: Pick<BrepProfile, 'loops' | 'toleranceMm'>): BrepProfileCertificate =>
  callGeometryRust('brep_profile_certify', { loops: profile.loops, toleranceMm: profile.toleranceMm })
export const verifyBrepProfileCertificate = (
  profile: Pick<BrepProfile, 'loops' | 'toleranceMm'>,
  certificate: BrepProfileCertificate,
): {
  status: 'verified'
  scope: 'represented-profile-topology'
  spans: number
  pieces: number
  nestingDepth: number[]
} =>
  callGeometryRust('brep_profile_verify_certificate', {
    loops: profile.loops,
    toleranceMm: profile.toleranceMm,
    certificate,
  })

/** Exact decimal integer ratios in mm²; UI must not relabel a rounded Number
 * as an exact bound. The scope still excludes construction and 3D validity. */
export interface BrepProfileAreaInterval {
  lower: [string, string]
  upper: [string, string]
}
export interface BrepProfileMeasureCertificate {
  version: number
  scope: 'represented-profile-topology-and-area'
  topology: BrepProfileCertificate
  areaDepth: number
  areaMm2: BrepProfileAreaInterval
}
export const certifyBrepProfileMeasure = (
  profile: Pick<BrepProfile, 'loops' | 'toleranceMm'>,
  maximumAreaWidthMm2: number,
): BrepProfileMeasureCertificate =>
  callGeometryRust('brep_profile_certify_measure', {
    loops: profile.loops,
    toleranceMm: profile.toleranceMm,
    maximumAreaWidthMm2,
  })
export const verifyBrepProfileMeasureCertificate = (
  profile: Pick<BrepProfile, 'loops' | 'toleranceMm'>,
  certificate: BrepProfileMeasureCertificate,
): {
  status: 'verified'
  scope: 'represented-profile-topology-and-area'
  spans: number
  pieces: number
  nestingDepth: number[]
  areaMm2: BrepProfileAreaInterval
} =>
  callGeometryRust('brep_profile_verify_measure_certificate', {
    loops: profile.loops,
    toleranceMm: profile.toleranceMm,
    certificate,
  })

export type BrepOffsetJoinStyle = 'bevel' | 'miter' | 'round'
export interface BrepOffsetWireCertificate {
  version: number
  scope: 'represented-joined-normal-offset-wire-approximation'
  source: string
  closed: boolean
  joinStyle: BrepOffsetJoinStyle
  parts: { parameters: number[]; points: [number, number][] }[]
  joins: [number, number][][]
}
/** Joined one-sided offset wire with an independently checked Hausdorff bound.
 * Filled-region clipping/topology and solid validity remain separate claims. */
export const offsetBrepWireCertified = (
  curves: NurbsCurve[],
  distanceMm: number,
  maximumDeviationMm: number,
  closed: boolean,
  joinStyle: BrepOffsetJoinStyle,
  miterLimitMm: number,
): {
  curves: NurbsCurve[]
  certificate: BrepOffsetWireCertificate
  distanceMm: number
  maximumDeviationMm: number
  geometryStatus: 'bounded_approximation'
} =>
  callGeometryRust('brep_profile_offset_wire_certified', {
    curves,
    distanceMm,
    maximumDeviationMm,
    closed,
    joinStyle,
    miterLimitMm,
  })
export const verifyBrepOffsetWireCertificate = (
  curves: NurbsCurve[],
  distanceMm: number,
  maximumDeviationMm: number,
  miterLimitMm: number,
  certificate: BrepOffsetWireCertificate,
): {
  status: 'verified'
  scope: 'represented-joined-normal-offset-wire-approximation'
  segments: number
  maximumDeviationMm: number
} =>
  callGeometryRust('brep_profile_verify_offset_wire_certificate', {
    curves,
    distanceMm,
    maximumDeviationMm,
    miterLimitMm,
    certificate,
  })

export interface BrepOffsetRegionCertificate {
  version: number
  scope: 'represented-offset-positive-region-regularization'
  source: string
  joinStyle: BrepOffsetJoinStyle
  originalTopology: BrepProfileCertificate
  wires: BrepOffsetWireCertificate[]
  exactRings: [BrepExactRatio, BrepExactRatio][][]
}
/** Positive-winding cleanup of bounded joined offset wires, with exact crossing
 * and overlap removal. This scope is distinct from a Minkowski-region proof. */
export const offsetBrepRegionsCertified = (
  profile: Pick<BrepProfile, 'loops' | 'toleranceMm'>,
  distanceMm: number,
  maximumDeviationMm: number,
  joinStyle: BrepOffsetJoinStyle = 'round',
  miterLimitMm = Math.max(1, Math.abs(distanceMm) * 4),
): {
  components: BrepProfile[]
  certificate: BrepOffsetRegionCertificate
  distanceMm: number
  maximumDeviationMm: number
  geometryStatus: 'bounded_approximation'
  regularizationStatus: 'verified'
} =>
  callGeometryRust('brep_profile_offset_regions_certified', {
    loops: profile.loops,
    toleranceMm: profile.toleranceMm,
    distanceMm,
    maximumDeviationMm,
    joinStyle,
    miterLimitMm,
  })
export const verifyBrepOffsetRegions = (
  profile: Pick<BrepProfile, 'loops'>,
  distanceMm: number,
  maximumDeviationMm: number,
  miterLimitMm: number,
  certificate: BrepOffsetRegionCertificate,
): {
  status: 'verified'
  scope: 'represented-offset-positive-region-regularization'
  components: number
  rings: number
} =>
  callGeometryRust('brep_profile_verify_offset_regions_certificate', {
    loops: profile.loops,
    distanceMm,
    maximumDeviationMm,
    miterLimitMm,
    certificate,
  })

export type BrepExactRegionRings = [BrepExactRatio, BrepExactRatio][][]
/** Inclusion witnesses for filled regularized sets. The source/chord and disk
 * bounds are separate from any topology or Hausdorff claim for the final result. */
export interface BrepMinkowskiCertificate {
  version: number
  scope: 'represented-filled-minkowski-region-inclusions'
  source: string
  operation: 'sum' | 'offset'
  maximumSourceDeviationMm: number
  distanceMm: number
  firstPartition: string[][]
  secondPartition: string[][]
  diskInner: BrepExactRegionRings
  diskOuter: BrepExactRegionRings
  nominal: BrepExactRegionRings
  inner: BrepExactRegionRings
  outer: BrepExactRegionRings
}
export interface BrepMinkowskiResult {
  components: BrepProfile[]
  certificate: BrepMinkowskiCertificate
  nominalExactRings: BrepExactRegionRings
  innerExactRings: BrepExactRegionRings
  outerExactRings: BrepExactRegionRings
  exactSetResult: boolean
  geometryStatus: 'bounded_approximation'
  regionStatus: 'inclusion_verified'
  modelingStatus: 'validated' | 'refused'
  modelingRefusal: string | null
}
export const minkowskiBrepProfiles = (
  a: Pick<BrepProfile, 'loops'>,
  b: Pick<BrepProfile, 'loops'>,
  maximumSourceDeviationMm = 0.02,
): BrepMinkowskiResult =>
  callGeometryRust('brep_profile_minkowski_sum', { a: a.loops, b: b.loops, maximumSourceDeviationMm })
export const minkowskiOffsetBrepProfile = (
  a: Pick<BrepProfile, 'loops'>,
  distanceMm: number,
  maximumSourceDeviationMm = 0.02,
): BrepMinkowskiResult =>
  callGeometryRust('brep_profile_minkowski_offset', { loops: a.loops, distanceMm, maximumSourceDeviationMm })
export const verifyBrepMinkowskiCertificate = (
  a: Pick<BrepProfile, 'loops'>,
  b: Pick<BrepProfile, 'loops'>,
  certificate: BrepMinkowskiCertificate,
): {
  status: 'verified'
  scope: 'represented-filled-minkowski-region-inclusions'
  exactSetResult: boolean
  nominalExactRings: BrepExactRegionRings
  innerExactRings: BrepExactRegionRings
  outerExactRings: BrepExactRegionRings
} => callGeometryRust('brep_profile_verify_minkowski_certificate', { a: a.loops, b: b.loops, certificate })

export * from './brepCurveCertificates'
