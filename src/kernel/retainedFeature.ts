import type { BrepMesh, NurbsBrep } from './geometry/brep/core'
import { boreDisplayTolerance, finishBore, type FinishedBoreReport } from './geometry/brep/boreFinish'
import { ridgeCorner, type RidgeReport } from './geometry/brep/ridgeCorner'
import {
  isFeatureHistory,
  placementScale,
  sameFeatureData,
  type DirectFeatureHistory,
} from '../app/directFeatureHistory'
import { featureHistory } from './geometry/brep/featureHistory'
import { cadCandidateActive } from './cadCandidate'
import { solidFeatureDisplay, type SurfaceBodyWire } from './surfaceBodyPreview'
import { assertBrepMeshBounds } from './brepMeshBounds'

export interface FeatureTarget {
  id: string
  model: NurbsBrep
  previous?: DirectFeatureHistory
}
export interface RetainedFeatureRequest {
  history: DirectFeatureHistory
  target?: FeatureTarget
}
export type FeatureGeometry =
  | { kind: 'ridge'; model: NurbsBrep; report: RidgeReport }
  | { kind: 'bore'; model: NurbsBrep; report: FinishedBoreReport }
export type RetainedFeaturePreview = FeatureGeometry & {
  history: DirectFeatureHistory
  targetId: string | null
  lines: SurfaceBodyWire
  mesh: BrepMesh
}

function rebuild(h: DirectFeatureHistory, verifyAll = false): FeatureGeometry {
  if (!isFeatureHistory(h)) throw Error('Invalid feature history.')
  if (cadCandidateActive) {
    const { document, model, report, reportFrame, checkedRevisions } = featureHistory({
      action: verifyAll ? 'verify' : 'replay',
      document: h,
    })
    if (
      !sameFeatureData(h, document) ||
      reportFrame !== 'local' ||
      checkedRevisions !== (verifyAll ? h.revisions.length : 1)
    )
      throw Error('The rebuilt feature history differs from the request.')
    if (h.kind === 'ridge' && 'roofFaces' in report) return { kind: h.kind, model, report }
    if (h.kind === 'bore' && 'wallFaces' in report) return { kind: h.kind, model, report }
    throw Error('Unexpected feature report.')
  }
  if (h.placement) throw Error('Reopening a placed B-rep feature requires the CAD candidate.')
  if (h.kind === 'ridge') {
    const { model, report } = ridgeCorner({ action: 'round', stock: h.stock, plan: h.revisions[h.cursor]! })
    return { kind: h.kind, model, report }
  }
  const { model, report } = finishBore(h.stock, h.revisions[h.cursor]!)
  return { kind: h.kind, model, report }
}

/** Imported recipes never supply an output body, cached measurements or
 * mesh. Replaying a revision must not overwrite subsequent direct edits. */
export function retainedFeaturePreview(request: RetainedFeatureRequest): RetainedFeaturePreview {
  const { history, target } = request
  if (!isFeatureHistory(history)) throw Error('Invalid feature history.')
  let result: FeatureGeometry | undefined
  if (target) {
    if (typeof target.id !== 'string' || !target.id) throw Error('Missing target body.')
    if (target.previous) {
      const prior = target.previous
      if (
        !isFeatureHistory(prior) ||
        history.kind !== prior.kind ||
        !sameFeatureData(history.stock, prior.stock) ||
        !sameFeatureData(history.placement, prior.placement)
      )
        throw Error('The feature stock has changed.')
      const current = rebuild(prior)
      if (!sameFeatureData(target.model, current.model))
        throw Error('The body has changed since the feature was applied.')
      if (sameFeatureData(history.revisions[history.cursor], prior.revisions[prior.cursor])) result = current
    } else if (history.kind !== 'bore' || history.placement || !sameFeatureData(history.stock, target.model)) {
      throw Error('The through bore must use the selected body.')
    }
  }
  const feature = result ?? rebuild(history, !target && history.revisions.length > 1)
  const edgeTolerance =
    history.kind === 'bore' && feature.kind === 'bore'
      ? boreDisplayTolerance(history.revisions[history.cursor]!, feature.report) *
        Math.min(1, placementScale(history.placement))
      : undefined
  const { mesh, lines } = solidFeatureDisplay(feature.model, feature.model.faces.length > 128 ? 4 : 12, edgeTolerance)
  assertBrepMeshBounds(feature.model, mesh.positions)
  return { ...feature, history, targetId: target?.id ?? null, mesh, lines }
}
