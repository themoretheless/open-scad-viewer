import { callGeometryRust } from './geometry/kernel'
import type { NurbsCurve } from './nurbsCurve'
import type { NurbsSurface } from './nurbsSurface'

type Point = [number, number, number]
export type ShapeEdge = 'u0' | 'u1' | 'v0' | 'v1'
/** How far two neighbouring surfaces agree along a common edge. */
export interface ShapeSeam {
  /** Place of the neighbour in the request. */
  other: number
  edge: ShapeEdge
  otherEdge: ShapeEdge
  reverse: boolean
  continuity: 'none' | 'G0' | 'G1' | 'G2'
  maxGapMm: number
  maxAngleDeg: number
  maxCurvatureStep: number
  maxCurvaturePart: number
  line: Point[]
}
export interface ShapeLines {
  /** Edges of the zebra stripes. */
  zebra: Point[][]
  teeth: [Point, Point][]
  tips: Point[][]
  combScale: number
  /** Null for a straight curve or a flat surface. */
  minRadiusMm: number | null
  seams: ShapeSeam[]
}
export interface ShapeRequest {
  curve?: NurbsCurve
  surface?: NurbsSurface
  others: NurbsSurface[]
  /** Direction of view and the direction across the stripes. */
  view: Point
  across: Point
  /** Zero leaves the zebra out. */
  stripes: number
  combs: boolean
  /** Length of a tooth for a unit of curvature; without it the longest one takes a tenth of the shape. */
  combScale?: number | undefined
  limits?: SeamLimits | undefined
}
/** What still counts as joined, as smooth and as equally curved. */
export interface SeamLimits {
  maxGapMm: number
  maxAngleDeg: number
  /** Step of the curvature as a part of the larger one. */
  maxCurvaturePart: number
}
export const SEAM_LIMITS: Readonly<SeamLimits> = { maxGapMm: 0.01, maxAngleDeg: 0.1, maxCurvaturePart: 0.05 }
/** Lines over a curve or a surface, cheap enough to follow a control point while it is dragged. */
export const shapeLines = ({ curve, surface, combScale, limits, ...rest }: ShapeRequest): ShapeLines =>
  callGeometryRust('cad_shape_lines', {
    ...rest,
    ...limits,
    curve: curve ?? null,
    surface: surface ?? null,
    combScale: combScale ?? null,
  })
