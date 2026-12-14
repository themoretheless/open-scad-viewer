import type { NurbsSurface } from '../nurbsSurface'
import type { Vec3 } from './math3d'
import { callGeometryRust } from './kernel'

/** The infinite support of a patch. Planes use normal dot point = offset. */
export type AnalyticCarrier =
  | { kind: 'plane'; normal: Vec3; offset: number }
  | { kind: 'sphere'; center: Vec3; radius: number }
  | { kind: 'cylinder'; origin: Vec3; axis: Vec3; radius: number }
  | { kind: 'cone'; apex: Vec3; axis: Vec3; halfAngleRad: number }
  | { kind: 'torus'; center: Vec3; axis: Vec3; major: number; minor: number }

export interface SurfaceRecognition {
  carrier: AnalyticCarrier | null
  distanceUpperMm: number | null
  toleranceMm: number
  withinTolerance: boolean
  permitsTopologyChange: false
}

/** Suggest a carrier or check a supplied one against the entire patch.
 * A loose or absent upper bound leaves membership undecided. */
export const recognizeAnalyticSurface = (
  surface: NurbsSurface,
  toleranceMm = 1e-7,
  carrier?: AnalyticCarrier,
): SurfaceRecognition =>
  callGeometryRust('nurbs_recognize_surface', { surface, toleranceMm, ...(carrier ? { carrier } : {}) })

export interface RotationalReduction {
  surface: NurbsSurface
  carrier: Extract<AnalyticCarrier, { kind: 'cylinder' | 'cone' }>
  axialDirection: 'u' | 'v'
  removedPoles: number
  /** Bound on the UV-preserving displacement over the entire original tensor. */
  deviationUpperMm: number
  /** Separate residual for the reduced carrier against the analytic support. */
  analyticResidualMm: number
}
export function reduceRevolvedSurface(
  surface: NurbsSurface,
  toleranceMm = 1e-3,
  analyticToleranceMm = 1e-7,
  maxWork = 250000,
): RotationalReduction {
  return callGeometryRust('nurbs_reduce_revolved_surface', { surface, toleranceMm, analyticToleranceMm, maxWork })
}
