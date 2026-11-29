import { readRetainedProfileViewportEvidence } from './retainedProfileEvidence'
export { readSweepViewportEvidence, type SweepViewportEvidence } from './sweepViewportEvidence'
import { readNativeGeometryData, type ProbedJson } from '../../nativeGeometrySnapshot'
import { readAnnularG2Evidence } from '../../annularG2Evidence'
import type { NativeGeometryArtifact } from '../../../core/nativeGeometry'
/** Presentation of native constructor-owned body error; no Solid admission. */
export function readSweepBodyBoundaryViewportEvidence(artifact: NativeGeometryArtifact | undefined) {
  if (!artifact || artifact.kind !== 'brep') return null
  try {
    const report = readNativeGeometryData(artifact)?.sweepBodyBoundaryEvidence
    if (
      !report ||
      report.globalEmbeddingCertified !== false ||
      report.boundaryErrorScope !== 'constructor-owned-retained-wall-and-cap-union'
    )
      return null
    const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v) && v >= 0
    const upper = finite(report.boundaryErrorUpper) ? report.boundaryErrorUpper : null
    const budget = finite(report.budget) ? report.budget : null
    const walls = report.retainedWalls
    const wallsProved =
      walls?.certified === true &&
      walls.faceCoverageCertified === true &&
      walls.coefficientFamilyCertified === true &&
      Number.isSafeInteger(walls.inspectedFaces) &&
      walls.inspectedFaces > 0 &&
      walls.inspectedFaces <= 1024 &&
      Number.isSafeInteger(walls.exactWork) &&
      walls.exactWork >= 0 &&
      walls.exactWork <= 1000000
    const filling = report.retainedAnnularFilling,
      groups = report.capFaceGroups,
      caps = report.capFaces
    const work = (v: unknown): v is number => Number.isSafeInteger(v) && Number(v) >= 0 && Number(v) <= 1000000
    // Validate only the native receipt's declared coverage and ledger. All
    // filling/UV/geometry decisions remain Rust-owned and Solid audits afresh.
    const flatGroups =
      Array.isArray(groups) && groups.length === 2 && groups.every((g: unknown) => Array.isArray(g) && g.length > 0)
        ? groups.flat()
        : null
    const annularCapsProved =
      report.capRepresentation === 'radial-annular' &&
      report.closedPath === false &&
      report.retainedCaps === null &&
      report.capProjection === null &&
      Array.isArray(report.planarCapFaces) &&
      report.planarCapFaces.length === 0 &&
      flatGroups !== null &&
      Array.isArray(caps) &&
      caps.length <= 1024 &&
      caps.length === flatGroups.length &&
      new Set(caps).size === caps.length &&
      caps.every(
        (f: unknown, i: number) => Number.isSafeInteger(f) && Number(f) >= 0 && Number(f) < 1024 && f === flatGroups[i],
      ) &&
      walls?.inspectedFaces + caps.length <= 1024 &&
      filling?.method === 'authored-smooth-endpoint-annular-filling' &&
      filling.sourceFillingCovered === true &&
      filling.sourceUvFacesInjective === true &&
      filling.sourceUvPairsClassified === true &&
      filling.solidGeometryCertified === false &&
      work(filling.exactWork) &&
      work(filling.constructionExactWork) &&
      work(filling.fillingExactWork) &&
      work(filling.selectionExactWork ?? 0) &&
      work(report.capSelectionExactWork ?? 0) &&
      (filling.selectionExactWork ?? 0) === (report.capSelectionExactWork ?? 0) &&
      filling.exactWork ===
        (filling.selectionExactWork ?? 0) + filling.constructionExactWork + filling.fillingExactWork &&
      Number.isSafeInteger(filling.products) &&
      filling.products >= 0 &&
      filling.products <= 100000 &&
      Number.isSafeInteger(filling.endpointCells) &&
      filling.endpointCells >= 0 &&
      filling.endpointCells <= 100000 &&
      Array.isArray(report.filledCapErrorUpper) &&
      report.filledCapErrorUpper.length === 2 &&
      report.filledCapErrorUpper.every(finite) &&
      Array.isArray(filling.filledCapErrorUpper) &&
      filling.filledCapErrorUpper.length === 2 &&
      filling.filledCapErrorUpper.every((v: unknown, i: number) => v === report.filledCapErrorUpper[i]) &&
      budget !== null &&
      filling.withinBudget === report.filledCapErrorUpper.every((v: number) => v <= budget) &&
      upper !== null &&
      report.filledCapErrorUpper.every((v: number) => v <= upper)
    const capsProved =
      report.closedPath === true
        ? report.retainedCaps === null && report.filledCapErrorUpper === null
        : annularCapsProved ||
          ((report.capRepresentation === undefined || report.capRepresentation === 'legacy') &&
            (report.capSelectionExactWork === undefined ||
              (work(report.capSelectionExactWork) &&
                work(report.retainedCaps?.exactWork) &&
                report.capSelectionExactWork + report.retainedCaps.exactWork <= 1000000)) &&
            report.closedPath === false &&
            report.retainedCaps?.exact === true &&
            report.capProjection?.idealCapDomainsCertified === true &&
            Array.isArray(report.filledCapErrorUpper) &&
            report.filledCapErrorUpper.length === 2 &&
            report.filledCapErrorUpper.every(finite) &&
            Array.isArray(report.capProjection.normalDots) &&
            report.capProjection.normalDots.length === 2 &&
            report.capProjection.normalDots.every(
              (dot: unknown) =>
                Array.isArray(dot) &&
                dot.length === 2 &&
                dot.every((v: unknown) => typeof v === 'number' && Number.isFinite(v)) &&
                dot[0] <= dot[1] &&
                (dot[0] > 0 || dot[1] < 0),
            ))
    const complete =
      report.boundaryContinuousBound === true &&
      wallsProved &&
      capsProved &&
      upper !== null &&
      budget !== null &&
      typeof report.boundaryErrorWithinBudget === 'boolean' &&
      report.boundaryErrorWithinBudget === upper <= budget
    return {
      ...readRetainedProfileViewportEvidence(report.retainedSmoothness?.walls ?? report.profileSmoothness),
      ...readAnnularG2Evidence(report.retainedSmoothness),
      nodeId: artifact.nodeId,
      continuousBound: complete,
      errorUpper: complete ? upper : null,
      budget,
      withinBudget: complete ? (report.boundaryErrorWithinBudget as boolean) : null,
    }
  } catch {
    return null
  }
}
/** Validate transport scope, coverage and work; all jet decisions are native. */
function readRetainedDecompositionProof(decomposition: ProbedJson, order: 1 | 2) {
  const decompositionDeclared =
    decomposition?.method === 'exact-retained-decomposition-strip-jets' &&
    decomposition.scope === 'within-source-profile-decomposition-only' &&
    decomposition.requestedOrder === order &&
    decomposition.allProfileJoinsCertified === false &&
    decomposition.closedProfileSeamsCertified === false &&
    decomposition.sourceFrameSmoothnessCertified === false &&
    decomposition.capJoinsCertified === false &&
    decomposition.continuousBound === false &&
    decomposition.solidCertified === false
  const decompositionJoinCount =
    decompositionDeclared &&
    Number.isSafeInteger(decomposition.expectedJoins) &&
    decomposition.expectedJoins > 0 &&
    decomposition.expectedJoins <= 4096
      ? (decomposition.expectedJoins as number)
      : null
  const certified =
    decomposition === undefined || (decompositionDeclared && decomposition.expectedJoins === 0)
      ? null
      : decompositionDeclared &&
        decompositionJoinCount !== null &&
        decomposition.coverageComplete === true &&
        decomposition.decompositionJoinsCertified === true &&
        decomposition.reason === null &&
        decomposition.checkedJoins === decompositionJoinCount &&
        Array.isArray(decomposition.joins) &&
        decomposition.joins.length === decompositionJoinCount &&
        Number.isSafeInteger(decomposition.exactWork) &&
        decomposition.exactWork > 0 &&
        decomposition.exactWork <= 1000000 &&
        decomposition.joins.every(
          (j: ProbedJson) =>
            Number.isSafeInteger(j.leftPatch) &&
            j.leftPatch >= 0 &&
            j.leftPatch < 4096 &&
            Number.isSafeInteger(j.rightPatch) &&
            j.rightPatch >= 0 &&
            j.rightPatch < 4096 &&
            j.leftPatch !== j.rightPatch &&
            j.certified === true &&
            j.exactIdentity === true &&
            j.regularityCertified === true &&
            j.reason === 'exact-regular-projective-strip-jets' &&
            Number.isSafeInteger(j.exactWork) &&
            j.exactWork > 0,
        ) &&
        new Set(decomposition.joins.map((j: ProbedJson) => `${j.leftPatch}:${j.rightPatch}`)).size ===
          decompositionJoinCount &&
        decomposition.joins.reduce((sum: number, j: ProbedJson) => sum + j.exactWork, 0) === decomposition.exactWork
  return { certified, count: decompositionJoinCount }
}

/** Scoped original-transport patch error; never a body, mesh or embedding proof. */
function closedFrameCertified(closed: ProbedJson, order: 1 | 2) {
  return closed === undefined
    ? null
    : ((closed?.method === 'exact-original-authored-endpoint-jets-and-frame-cover' &&
        closed.scope === 'closed-original-authored-frame-only') ||
        (closed?.method === 'exact-original-path-twist-endpoint-jets-and-frame-cover' &&
          closed.scope === 'closed-original-path-frame-only') ||
        (closed?.method === 'exact-original-guided-endpoint-jets-and-joint-frame-cover' &&
          closed.scope === 'closed-original-guided-frame-only')) &&
        closed.requestedOrder === order &&
        closed.closedSourceFrameSmoothnessCertified === true &&
        closed.reason === null &&
        closed.pathSeamCertified === false &&
        closed.retainedSeamsCertified === false &&
        closed.profileJoinsCertified === false &&
        closed.capJoinsCertified === false &&
        closed.continuousBound === false &&
        closed.solidCertified === false &&
        Number.isSafeInteger(closed.cells) &&
        closed.cells > 0 &&
        closed.cells <= 10000 &&
        Number.isSafeInteger(closed.exactWork) &&
        closed.exactWork > 0 &&
        closed.exactWork <= 1000000
}

export function readSweepPatchViewportEvidence(artifact: NativeGeometryArtifact | undefined) {
  if (!artifact || artifact.kind !== 'patches') return null
  try {
    const report = readNativeGeometryData(artifact)?.sweepPatchEvidence
    if (report?.method !== 'progressive-fourfold-section-refinement' || report.accepted !== true) return null
    const finite = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v) && v >= 0
    const budget = finite(report.budget) ? report.budget : null
    const cellLimit = report.errorCertificateMaxCells ?? 10000
    const productLimit = report.decompositionMaxProducts ?? 1000000
    const limitsValid =
      Number.isSafeInteger(cellLimit) &&
      cellLimit >= 0 &&
      cellLimit <= 100000 &&
      Number.isSafeInteger(productLimit) &&
      productLimit >= 0 &&
      productLimit <= 1000000
    const complete =
      limitsValid &&
      report.continuousBound === true &&
      report.roundingCertified === true &&
      report.continuousErrorScope === 'retained-patches-relative-to-original-profile-transport' &&
      finite(report.continuousErrorUpper) &&
      report.knownProfileErrorUpper === report.continuousErrorUpper &&
      budget !== null &&
      report.continuousErrorUpper <= budget &&
      Number.isSafeInteger(report.errorCertificateCells) &&
      report.errorCertificateCells >= 0 &&
      report.errorCertificateCells <= cellLimit &&
      Number.isSafeInteger(report.decompositionProducts) &&
      report.decompositionProducts >= 0 &&
      report.decompositionProducts <= productLimit
    const regularity = report.retainedPatchRegularity
    const surfaceRegularityCertified =
      regularity?.method === 'actual-retained-patch-shared-jacobian-regularity' &&
      regularity.surfaceRegularityCertified === true &&
      regularity.continuousBound === false &&
      regularity.globalEmbeddingCertified === false &&
      regularity.solidCertified === false &&
      Number.isSafeInteger(regularity.cells) &&
      regularity.cells >= 0 &&
      regularity.cells <= 10000 &&
      Array.isArray(regularity.unresolvedPatches) &&
      regularity.unresolvedPatches.length === 0
    const frame = report.sourceFrameRegularity
    const sourceFrameRegularityCertified =
      frame === undefined
        ? null
        : (frame?.method === 'original-path-adaptive-frenet-frame-regularity' ||
            frame?.method === 'original-path-adaptive-fixed-normal-frame-regularity') &&
          frame.regularityCertified === true &&
          frame.continuousBound === false &&
          frame.surfaceRegularityCertified === false &&
          frame.globalEmbeddingCertified === false &&
          Number.isSafeInteger(frame.cells) &&
          frame.cells >= 0 &&
          frame.cells <= 10000 &&
          Number.isSafeInteger(frame.certifiedIntervals) &&
          frame.certifiedIntervals > 0 &&
          frame.certifiedIntervals <= frame.cells
    const smoothness = report.sourceFrameSmoothness
    const sourceFrameC2Certified =
      smoothness === undefined
        ? null
        : smoothness?.method === 'original-frame-continuity-and-nondegeneracy-cover' &&
          smoothness.scope === 'open-original-frame-only' &&
          smoothness.requestedOrder === 2 &&
          smoothness.sourceFrameSmoothnessCertified === true &&
          smoothness.reason === null &&
          smoothness.retainedSeamsCertified === false &&
          smoothness.profileJoinsCertified === false &&
          smoothness.capJoinsCertified === false &&
          smoothness.continuousBound === false &&
          smoothness.solidCertified === false &&
          Number.isSafeInteger(smoothness.cells) &&
          smoothness.cells > 0 &&
          smoothness.cells <= 10000 &&
          Number.isSafeInteger(smoothness.exactWork) &&
          smoothness.exactWork >= 0 &&
          smoothness.exactWork <= 1000000
    const closedSourceFrameC1Certified = closedFrameCertified(report.closedSourceFrameSmoothnessC1, 1)
    const closedSourceFrameC2Certified = closedFrameCertified(report.closedSourceFrameSmoothness, 2)
    const decomposition = readRetainedDecompositionProof(report.retainedDecompositionSmoothness, 2)
    const decompositionG2Certified = decomposition.certified
    const decompositionJoinCount = decomposition.count
    const fallback = report.retainedDecompositionG1Fallback
    const g1 = readRetainedDecompositionProof(fallback?.g1 ?? undefined, 1)
    const g2 = readRetainedDecompositionProof(fallback?.g2, 2)
    const fallbackDeclared =
      fallback?.method === 'exact-retained-decomposition-smoothness' &&
      fallback.scope === 'within-source-profile-decomposition-only' &&
      fallback.allProfileJoinsCertified === false &&
      fallback.closedProfileSeamsCertified === false &&
      fallback.sourceFrameSmoothnessCertified === false &&
      fallback.capJoinsCertified === false &&
      fallback.continuousBound === false &&
      fallback.solidCertified === false &&
      Number.isSafeInteger(fallback.maxExactWork) &&
      fallback.maxExactWork >= 0 &&
      fallback.maxExactWork <= 1000000 &&
      Number.isSafeInteger(fallback.exactWork) &&
      fallback.exactWork >= 0 &&
      fallback.exactWork <= fallback.maxExactWork &&
      Number.isSafeInteger(fallback.g2?.exactWork) &&
      fallback.g2.exactWork >= 0 &&
      fallback.g2.exactWork <= Math.floor(fallback.maxExactWork / 2) &&
      fallback.exactWork === fallback.g2.exactWork + (fallback.g1?.exactWork ?? 0)
    const decompositionG1Certified =
      fallback === undefined || (g2.count === null && g1.count === null)
        ? null
        : fallbackDeclared &&
          fallback.decompositionG1Certified === true &&
          (fallback.g1 === null ? g2.certified === true : g1.certified === true && g1.count === g2.count)
    return {
      nodeId: artifact.nodeId,
      decompositionG1Certified,
      decompositionG2Certified,
      decompositionJoinCount,
      closedSourceFrameC1Certified,
      closedSourceFrameC2Certified,
      sourceFrameC2Certified,
      sourceFrameRegularityCertified,
      surfaceRegularityCertified,
      continuousBound: complete,
      errorUpper: complete ? (report.continuousErrorUpper as number) : null,
      budget,
      reason: complete
        ? null
        : typeof report.errorCertificateReason === 'string'
          ? report.errorCertificateReason
          : null,
    }
  } catch {
    return null
  }
}
