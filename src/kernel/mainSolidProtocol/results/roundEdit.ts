import type { NurbsBrep } from '../../geometry/brep/core'
import type { DirectOperation, DirectReport } from '../../geometry/brep/directEdit'

/** A new radius takes the chosen faces away, and the report counts the edges under them. */
export function roundsMatch(edit: DirectOperation<string>, r: DirectReport, model?: NurbsBrep) {
  if (edit.kind !== 'resize-round') return r.roundedEdges === undefined && r.keptEdges === undefined
  const { roundedEdges: changed, keptEdges: kept, oldRadiiMm: old } = r
  return (
    Number.isSafeInteger(changed) &&
    changed! >= 1 &&
    Number.isSafeInteger(kept) &&
    kept! >= 0 &&
    Array.isArray(old) &&
    old.length === 2 &&
    old.every(x => Number.isFinite(x) && x > 0) &&
    old[0]! <= old[1]! &&
    (!model || edit.faceIds.every(id => !model.topologyIds?.faces.includes(id)))
  )
}
