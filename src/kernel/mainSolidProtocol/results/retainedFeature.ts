import { boreDisplayTolerance } from '../../geometry/brep/boreFinish'
import { meshEdgeLines } from '../../geometry/brep/edgeChords'
import {
  sameFeatureData,
  placementScale,
  isFeatureHistory,
  type DirectFeatureHistory,
  type RidgeHistory,
  type BoreHistory,
} from '../../../app/directFeatureHistory'
import type { RetainedFeaturePreview } from '../../retainedFeature'
import type { FinishedBoreReport, RidgeReport } from '../../geometry/brep'
import { assertBrepMeshBounds } from '../../brepMeshBounds'
import { isObjectRecord, isNonnegativeFinite } from './predicates'
import { closedModel, previewMesh } from './retainedCad'

const count = (n: number) => Number.isSafeInteger(n) && n > 0
const index = (i: number, n: number) => Number.isSafeInteger(i) && i >= 0 && i < n
const positive = (v: number) => Number.isFinite(v) && v > 0
const close = (a: number, b: number) => Number.isFinite(a) && Math.abs(a - b) <= 1e-12 * Math.max(1, Math.abs(b))
const list = (v: number[], n: number) =>
  Array.isArray(v) && v.length <= n && v.every(i => index(i, n)) && new Set(v).size === v.length
const finite = (v: number[], n: number) => Array.isArray(v) && v.length === n && v.every(Number.isFinite)

function ridge(r: RidgeReport, h: RidgeHistory, p: RetainedFeaturePreview) {
  const {
      apex: [x, y, z],
      rim,
      toleranceMm,
    } = h.stock,
    plan = h.revisions[h.cursor]!
  const {
    transitionMm: [lo, hi],
  } = plan
  return (
    count(r.roofFaces) &&
    r.roofFaces + rim.length + 1 === p.model.faces.length &&
    p.model.shells.length === 1 &&
    list(r.smoothEdges, p.model.edges.length) &&
    r.smoothEdges.length > 0 &&
    list(r.interactingFaces, r.roofFaces) &&
    list(r.clippedEnds, rim.length) &&
    (!r.clippedEnds.length || !!plan.trimToWalls) &&
    isNonnegativeFinite(r.maxPositionGapMm) &&
    r.maxPositionGapMm < toleranceMm &&
    isNonnegativeFinite(r.maxGradientGap) &&
    r.maxGradientGap < 1e-6 &&
    isNonnegativeFinite(r.maxHessianGapPerMm) &&
    r.maxHessianGapPerMm < 1e-5 &&
    positive(r.minimumHeightMm) &&
    isNonnegativeFinite(r.materialAllowanceMm) &&
    positive(r.cornerRadiusMm) &&
    (plan.crownRadiusMm === undefined || close(r.cornerRadiusMm, plan.crownRadiusMm)) &&
    positive(r.volumeMm3) &&
    positive(r.originalVolumeMm3) &&
    r.volumeMm3 < r.originalVolumeMm3 &&
    finite(r.centreMm, 3) &&
    r.centreMm[0] === x &&
    r.centreMm[1] === y &&
    close(r.centreMm[2], z - (lo + hi) / 2) &&
    Array.isArray(r.arms) &&
    r.arms.length === rim.length &&
    r.arms.every(
      (a, i) =>
        a &&
        a.requestedRadiusMm === plan.radiiMm[i] &&
        index(a.face, r.roofFaces) &&
        finite(a.chartPoint, 2) &&
        finite(a.radiusIntervalMm, 2) &&
        positive(a.radiusIntervalMm[0]) &&
        a.radiusIntervalMm[0] <= a.radiusIntervalMm[1] &&
        a.requestedRadiusMm >= a.radiusIntervalMm[0] - toleranceMm &&
        a.requestedRadiusMm <= a.radiusIntervalMm[1] + toleranceMm,
    )
  )
}
function bore(r: FinishedBoreReport, h: BoreHistory, p: RetainedFeaturePreview) {
  const plan = h.revisions[h.cursor]!
  const { channel, ends, boreRadiusMm } = plan
  meshEdgeLines(p.model, p.mesh, boreDisplayTolerance(plan, r) * Math.min(1, placementScale(h.placement)), p.lines)
  const volume = channel
    ? Math.PI *
      (channel.radiiMm[1] - channel.radiiMm[0]) *
      (channel.radiiMm[1] + channel.radiiMm[0]) *
      (channel.zMm[1] - channel.zMm[0])
    : 0
  const n = 4 * (1 + ends.reduce((n, e) => n + (e.kind === 'sharp' ? 0 : e.kind === 'counterbore' ? 2 : 1), 0))
  const f = p.model.faces
  return (
    count(r.sourceFaces) &&
    count(r.cutFaces) &&
    f.length === r.resultFaces &&
    p.model.shells.length === r.resultShells &&
    r.resultShells === (channel ? 2 : 1) &&
    p.model.bodies[0]!.innerShells.length === r.resultShells - 1 &&
    positive(r.heightMm) &&
    positive(r.boreRadiusUpperMm) &&
    r.boreRadiusUpperMm >= boreRadiusMm &&
    positive(r.exteriorRadiusLowerMm) &&
    positive(r.radialClearanceLowerMm) &&
    r.radialClearanceLowerMm <= r.exteriorRadiusLowerMm - r.boreRadiusUpperMm &&
    list(r.capFaces, f.length) &&
    r.capFaces.length === 2 &&
    r.capFaces.every(i => f[i]!.holes.length === 1) &&
    list(r.wallFaces, f.length) &&
    r.wallFaces.length === n &&
    r.wallFaces.every(i => !r.capFaces.includes(i)) &&
    finite(r.endCutMm3, 2) &&
    r.endCutMm3.every((v, i) => (ends[i]!.kind === 'sharp' ? v === 0 : v > 0)) &&
    close(r.channelVolumeMm3, volume)
  )
}

export function validFeaturePreview(
  value: unknown,
  h: DirectFeatureHistory,
  id: string | null,
): value is RetainedFeaturePreview {
  if (!isObjectRecord(value) || !isFeatureHistory(h) || !sameFeatureData(value.history, h) || value.targetId !== id)
    return false
  const p = value as unknown as RetainedFeaturePreview
  if (
    !closedModel(p.model) ||
    p.model.bodies.length !== 1 ||
    !p.report ||
    !p.mesh ||
    !previewMesh(p, p.model, h.kind === 'bore' ? 513 : 25)
  )
    return false
  const { positions, indices, report, faceIds, topologyFaceIds } = p.mesh
  if (
    !report?.closed ||
    !positive(report.signedVolumeMm3) ||
    report.triangleCount * 3 !== indices.length ||
    report.vertexCount * 3 !== positions.length ||
    !Array.isArray(faceIds) ||
    !Array.isArray(topologyFaceIds) ||
    faceIds.length * 3 !== indices.length ||
    topologyFaceIds.length !== faceIds.length ||
    new Set(faceIds).size !== p.model.faces.length ||
    faceIds.some((f, i) => !index(f, p.model.faces.length) || topologyFaceIds[i] !== p.model.topologyIds!.faces[f])
  )
    return false
  try {
    assertBrepMeshBounds(p.model, positions)
    return p.kind === 'bore' && h.kind === 'bore'
      ? bore(p.report, h, p)
      : p.kind === 'ridge' && h.kind === 'ridge' && ridge(p.report, h, p)
  } catch {
    return false
  }
}
