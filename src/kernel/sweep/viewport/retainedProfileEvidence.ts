import type { SweepViewportEvidence } from './sweepViewportEvidence'
import type { ProbedJson } from '../../nativeGeometrySnapshot'
import { MAX_SWEEP_SEAM_WORK } from '../../nurbsSweepAudit'

function hasUniqueNonNegativeSafeIntegers(arr: unknown[]): boolean {
  const seen = new Set<number>()
  for (let i = 0; i < arr.length; i++) {
    const v = arr[i]
    if (typeof v !== 'number' || !Number.isSafeInteger(v) || v < 0 || seen.has(v)) return false
    seen.add(v)
  }
  return true
}

export function readRetainedProfileViewportEvidence(
  smooth: ProbedJson,
): Pick<
  SweepViewportEvidence,
  | 'profileG2Certified'
  | 'profileG1Certified'
  | 'profileSeamCount'
  | 'stationG1Certified'
  | 'stationG2Certified'
  | 'stationSeamCount'
  | 'stationContinuity'
  | 'capContinuity'
> {
  const profile = smooth?.profile
  const smoothnessDeclared =
    smooth?.method === 'retained-miter-profile-joins' &&
    smooth.scope === 'wall-profile-seams' &&
    Array.isArray(smooth.edgeIds) &&
    Array.isArray(profile?.seams)
  const completeExtraction =
    smoothnessDeclared &&
    smooth.extractionComplete === true &&
    Array.isArray(smooth.unclassifiedFaces) &&
    smooth.unclassifiedFaces.length === 0 &&
    Array.isArray(smooth.unpairedEdges) &&
    smooth.unpairedEdges.length === 0 &&
    smooth.edgeIds.length > 0 &&
    hasUniqueNonNegativeSafeIntegers(smooth.edgeIds)
  const auditCertified = (audit: ProbedJson, order: 1 | 2, availableWork: number) =>
    completeExtraction &&
    audit?.method === 'constant-projective-strip-jets' &&
    audit.exactG1G2Certified === true &&
    audit.certifiedOrder === order &&
    Array.isArray(audit.seams) &&
    smooth.edgeIds.length === audit.seams.length &&
    Number.isSafeInteger(audit.exactWork) &&
    audit.exactWork >= 0 &&
    audit.exactWork <= availableWork &&
    audit.seams.every(
      (seam: ProbedJson) =>
        seam &&
        seam.certified === true &&
        seam.exactIdentity === true &&
        seam.regularityCertified === true &&
        (seam.certifiedOrder === order || (order === 1 && seam.certifiedOrder === 2)),
    ) &&
    Array.isArray(audit.unresolvedSeams) &&
    audit.unresolvedSeams.length === 0
  const smoothnessBudget = smooth?.maxWork === undefined ? 1000000 : smooth.maxWork
  const validSmoothnessBudget =
    Number.isSafeInteger(smoothnessBudget) && smoothnessBudget >= 0 && smoothnessBudget <= MAX_SWEEP_SEAM_WORK
  const profileG2Certified = validSmoothnessBudget && auditCertified(profile, 2, smoothnessBudget)
  const profileG1Certified =
    profileG2Certified ||
    (validSmoothnessBudget &&
      smoothnessDeclared &&
      smooth.profileG1Certified === true &&
      smooth.g1Method === 'exact-projective-audit' &&
      Number.isSafeInteger(profile.exactWork) &&
      profile.exactWork >= 0 &&
      profile.exactWork <= smoothnessBudget &&
      smooth.exactWork === profile.exactWork + smooth.g1Audit?.exactWork &&
      auditCertified(smooth.g1Audit, 1, smoothnessBudget - profile.exactWork))
  const station = smooth?.station
  const stationEdges = station?.edgeIds
  const stationDeclared =
    station?.method === 'retained-miter-station-joins' &&
    station.scope === 'wall-station-seams' &&
    Array.isArray(stationEdges)
  const stationComplete =
    stationDeclared &&
    station.extractionComplete === true &&
    Array.isArray(station.unclassifiedFaces) &&
    station.unclassifiedFaces.length === 0 &&
    Array.isArray(station.unpairedEdges) &&
    station.unpairedEdges.length === 0 &&
    stationEdges.length > 0 &&
    hasUniqueNonNegativeSafeIntegers(stationEdges)
  const stationBudgetValid =
    stationDeclared &&
    validSmoothnessBudget &&
    Number.isSafeInteger(smooth.exactWork) &&
    smooth.exactWork >= 0 &&
    (!smooth.g1Audit || (Number.isSafeInteger(smooth.g1Audit.exactWork) && smooth.g1Audit.exactWork >= 0)) &&
    smooth.exactWork === profile?.exactWork + (smooth.g1Audit?.exactWork ?? 0) &&
    smooth.exactWork <= smoothnessBudget &&
    station?.maxWork === smoothnessBudget - smooth.exactWork &&
    Number.isSafeInteger(station?.exactWork) &&
    station.exactWork >= 0 &&
    Number.isSafeInteger(station.g2?.exactWork) &&
    station.g2.exactWork >= 0 &&
    (!station.g1Audit || (Number.isSafeInteger(station.g1Audit.exactWork) && station.g1Audit.exactWork >= 0)) &&
    station.exactWork === station.g2?.exactWork + (station.g1Audit?.exactWork ?? 0) &&
    station.exactWork <= station.maxWork &&
    smooth.totalExactWork === smooth.exactWork + station.exactWork
  const stationAuditCertified = (audit: ProbedJson, order: 1 | 2, available: number) =>
    stationComplete &&
    audit?.method === 'constant-projective-strip-jets' &&
    audit.exactG1G2Certified === true &&
    audit.certifiedOrder === order &&
    Number.isSafeInteger(audit.exactWork) &&
    audit.exactWork >= 0 &&
    audit.exactWork <= available &&
    Array.isArray(audit.seams) &&
    audit.seams.length === stationEdges.length &&
    audit.seams.every(
      (seam: ProbedJson) =>
        seam?.certified === true &&
        seam.exactIdentity === true &&
        seam.regularityCertified === true &&
        seam.certifiedOrder === order,
    ) &&
    Array.isArray(audit.unresolvedSeams) &&
    audit.unresolvedSeams.length === 0
  const stationG2Certified = stationBudgetValid && stationAuditCertified(station.g2, 2, station.maxWork)
  const stationG1Certified =
    stationG2Certified ||
    (stationBudgetValid &&
      station.stationG1Certified === true &&
      stationAuditCertified(station.g1Audit, 1, station.maxWork - station.g2.exactWork))
  const stationContinuity = stationG2Certified
    ? ('G2' as const)
    : stationG1Certified
      ? ('G1' as const)
      : ('C0' as const)
  return smoothnessDeclared
    ? {
        profileG2Certified,
        profileG1Certified,
        profileSeamCount: profile.seams.length,
        stationContinuity,
        ...(stationDeclared ? { stationG1Certified, stationG2Certified, stationSeamCount: stationEdges.length } : {}),
        ...(smooth.capContinuity === 'C0' || smooth.capContinuity === 'absent'
          ? { capContinuity: smooth.capContinuity }
          : {}),
      }
    : {}
}
