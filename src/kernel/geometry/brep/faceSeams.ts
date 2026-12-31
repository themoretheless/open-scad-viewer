import { SEAM_LIMITS, type SeamLimits } from '../../surfaceShape'
import { callGeometryRust } from '../kernel'
import type { NurbsBrep } from './core'

type Point = [number, number, number]
/** How two faces of a body, or two sheets that are not sewn together, meet along an edge. */
export interface FaceSeam {
  faces: [number, number]
  edges: [number, number]
  continuity: 'none' | 'G0' | 'G1' | 'G2'
  maxGapMm: number
  maxAngleDeg: number
  /** Step of the normal curvature across the edge, 1/mm. */
  maxCurvatureStep: number
  maxCurvaturePart: number
  /** Where the four numbers above were found. */
  places: [Point, Point, Point, Point]
  line: Point[]
}
/** Free edges within `reachMm` of each other count as one seam. The numbers are measured, not proven. */
export const faceSeams = (model: NurbsBrep, reachMm: number, limits: SeamLimits = SEAM_LIMITS): FaceSeam[] =>
  callGeometryRust<{ seams: FaceSeam[] }>('cad_face_seams', { model, reachMm, maxSeams: 200_000, ...limits }).seams
