import { displayImportedBrep, type NurbsBrep } from './geometry/brep/core'
import type { PolygonMesh } from './geometry/polygon'
import { meshToCage, subdivisionToBrep, type SmoothBodyAccuracy } from './geometry/subdivision'
import { closedModel } from './mainSolidProtocol/results/retainedCad'
import { validRepairMesh } from './mainSolidProtocol/results/manifoldRepair'

export interface SmoothBodyOptions {
  /** The mesh whose corners the smooth body follows. */
  mesh: PolygonMesh
  /** Edges that turn by more than this stay sharp; 180 keeps none. */
  sharpDegrees: number
  maxDeviationMm: number
}
export interface SmoothBody {
  brep: NurbsBrep
  mesh: PolygonMesh
  sharpEdges: number
  accuracy: SmoothBodyAccuracy
}

/** A smooth exact body that a closed mesh controls like a cage. */
export function smoothBody(options: SmoothBodyOptions): SmoothBody {
  const { cage, sharpEdges } = meshToCage(options.mesh, options.sharpDegrees)
  const found = subdivisionToBrep(cage, { sharpEdges, maxDeviationMm: options.maxDeviationMm })
  if (!found.model.bodies.length || found.model.shells.some(s => !s.closed))
    throw Error('SMOOTH_BODY_OPEN: the mesh is not closed')
  return {
    brep: found.model,
    mesh: displayImportedBrep(found.model),
    sharpEdges: found.sharpEdges,
    accuracy: found.accuracy,
  }
}

const size = (x: unknown) => typeof x === 'number' && Number.isFinite(x) && x >= 0
const count = (x: unknown) => size(x) && Number.isSafeInteger(x)
export function validSmoothBody(value: unknown): value is SmoothBody {
  const r = value as SmoothBody | null
  const a = r?.accuracy
  return (
    !!r &&
    !!a &&
    [a.distanceMm, a.normalDegrees, a.seamDegrees].every(size) &&
    [a.levels, a.replacedCorners, a.samples, r.sharpEdges].every(count) &&
    closedModel(r.brep) &&
    validRepairMesh(r.mesh)
  )
}
