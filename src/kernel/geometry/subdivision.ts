import { callGeometryRust } from './kernel'
import { normalizePolygonMesh } from './polygon'
import type { PolygonBuild, PolygonMesh } from './polygon'
import type { NurbsBrep } from './brep/core'
export interface SubdivisionCage {
  vertices: number[][]
  faces: number[][]
}
export interface SubdivisionRefined {
  cage: SubdivisionCage
  faceIds: number[]
}
/** How far a smooth body is from the limit surface, measured beside the irregular corners of the cage. */
export interface SmoothBodyAccuracy {
  levels: number
  replacedCorners: number
  samples: number
  distanceMm: number
  normalDegrees: number
  seamDegrees: number
}
/** The flat pieces of a mesh as one cage, with the edges that turn by more than `sharpDegrees`. */
export const meshToCage = (
  mesh: PolygonMesh,
  sharpDegrees = 30,
): { cage: SubdivisionCage; sharpEdges: [number, number][]; keptGroups: number } =>
  callGeometryRust('mesh_to_cage', { mesh, sharpDegrees })
/** The smooth limit surface of a cage in spline faces: a solid if the cage is closed. */
export const subdivisionToBrep = (
  cage: SubdivisionCage,
  options: {
    sharpEdges?: [number, number][]
    /** Edges whose faces turn by more than this stay sharp as well. */
    sharpDegrees?: number
    sharpCorners?: number[]
    maxDeviationMm?: number
  } = {},
): { model: NurbsBrep; sourceFaces: number[]; sharpEdges: number; accuracy: SmoothBodyAccuracy } =>
  callGeometryRust('subdivision_to_brep', {
    cage,
    sharpEdges: options.sharpEdges ?? [],
    sharpDegrees: options.sharpDegrees ?? null,
    sharpCorners: options.sharpCorners ?? [],
    maxDeviationMm: options.maxDeviationMm ?? 0.01,
  })
export const refineSubdivision = (cage: SubdivisionCage, levels = 2): SubdivisionRefined =>
  callGeometryRust('subdivision_refine', { cage, levels })
export const tessellateSubdivision = (cage: SubdivisionCage, levels = 2): PolygonBuild & { faceIds: number[] } =>
  normalizePolygonMesh(callGeometryRust('subdivision_tessellate', { cage, levels }))

import { validateSculptBrush, type GeometryDeformation, type GeometryBrush, type SculptBrush } from '../geometryEditing'
export const sculptSubdivision = (cage: SubdivisionCage, brush: SculptBrush): SubdivisionCage => {
  validateSculptBrush(brush)
  return callGeometryRust('subdivision_sculpt', { cage, brush })
}
export const deformSubdivision = (cage: SubdivisionCage, deformation: GeometryDeformation): SubdivisionCage =>
  callGeometryRust('subdivision_deform', { cage, deformation })
export const brushSubdivision = (cage: SubdivisionCage, brush: GeometryBrush): SubdivisionCage =>
  callGeometryRust('subdivision_brush', { cage, brush })
export const extrudeSubdivision = (profile: number[][], vector: number[]): SubdivisionCage =>
  callGeometryRust('subdivision_extrude', { profile, vector })
export const loftSubdivision = (sections: number[][][], caps = true): SubdivisionCage =>
  callGeometryRust('subdivision_loft', { sections, caps })
export const sweepSubdivision = (profile: number[][], path: number[][], up = [1, 0, 0], caps = true): SubdivisionCage =>
  callGeometryRust('subdivision_sweep', { profile, path, up, caps })
export const revolveSubdivision = (profile: number[][], segments = 32): SubdivisionCage =>
  callGeometryRust('subdivision_revolve', { profile, segments })
