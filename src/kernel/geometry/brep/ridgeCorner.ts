import { callGeometryRust } from '../kernel'
import type { NurbsBrep } from './core'

type Point = [number, number, number]
/** Millimetres. Rim order is counterclockwise in XY and fixes the arm order. */
export interface RidgeStock {
  apex: Point
  rim: Point[]
  baseZMm: number
  toleranceMm: number
}
export interface RidgeFillet {
  /** Normal-section radii along the developed ridges, one per rim vertex. */
  radiiMm: number[]
  /** Vertical drops from the apex to the crown boundary and the developed ridges. */
  transitionMm: [number, number]
  crownRadiusMm?: number
  trimToWalls?: boolean
}
export interface RidgeReport {
  roofFaces: number
  smoothEdges: number[]
  interactingFaces: number[]
  clippedEnds: number[]
  centreMm: Point
  cornerRadiusMm: number
  arms: {
    requestedRadiusMm: number
    radiusIntervalMm: [number, number]
    chartPoint: [number, number]
    face: number
  }[]
  maxPositionGapMm: number
  maxGradientGap: number
  maxHessianGapPerMm: number
  materialAllowanceMm: number
  minimumHeightMm: number
  /** Integrated analytically on the unrounded coefficients of the polynomial design. */
  volumeMm3: number
  originalVolumeMm3: number
}
type Blend = { stock: RidgeStock; source?: NurbsBrep; plan: RidgeFillet }
export type RidgeRequest =
  | { action: 'stock'; stock: RidgeStock }
  | (Blend & { action: 'round' })
  | (Blend & { action: 'verify'; model: NurbsBrep })
export type RidgeResult<A extends RidgeRequest['action'] = RidgeRequest['action']> = {
  schema: 'brep-ridge-corner/1'
  model: NurbsBrep
} & (A extends 'stock' ? { action: A; report: null } : { action: A; report: RidgeReport })

/** Construct or replay a C² star blend. Wall stops and bottom edges stay sharp. */
export function ridgeCorner<R extends RidgeRequest>(request: R): RidgeResult<R['action']> {
  return callGeometryRust('brep_ridge_corner', request)
}
