/** Explicit reconstruction: source meshes remain available to callers. */
import { callGeometryRust } from './kernel'
import { normalizePolygonMesh } from './polygon'
import type { PolygonMesh } from './polygon'
import type { SubdivisionCage } from './subdivision'
import type { SdfField } from './sdf'
import type { NurbsBrep } from './brep'
import type { NurbsMesh, PatchResolution } from './tessellation'
import { cadCandidateActive } from '../cadCandidate'
import type { NurbsSurface } from '../nurbsSurface'
export interface SampledDeviation {
  sampledMaxMm: number
  sampledRmsMm: number
  sampleCount: number
  errorBoundCertified: false
}
export interface SubdivisionReconstruction {
  cage: SubdivisionCage
  iterations: number
  vertexResidualBeforeMm: number
  vertexResidualAfterMm: number
  deviation: SampledDeviation
  correspondence: 'source_triangle_topology_one_refinement_step'
}
export interface NurbsSurfaceSet {
  patches: NurbsSurface[]
  faceIds: number[]
}
export interface NurbsPatchSet extends NurbsSurfaceSet {
  patches: NurbsSurface[]
  faceIds: number[]
  mode: 'faceted' | 'point_normal'
  sampledMaxDeviationMm: number
  sampleCount: number
  errorBoundCertified: false
}
export const meshToSdf = (mesh: PolygonMesh, signed = true): SdfField =>
  callGeometryRust('mesh_to_sdf', { mesh, signed })
export const meshToSubdivision = (mesh: PolygonMesh, iterations = 8): SubdivisionReconstruction =>
  callGeometryRust('mesh_to_subdivision', { mesh, iterations })
export const meshToNurbs = (
  mesh: PolygonMesh,
  mode: NurbsPatchSet['mode'] = 'faceted',
  maxDeviationMm = 0,
): NurbsPatchSet => callGeometryRust('mesh_to_nurbs', { mesh, mode, maxDeviationMm })
export function tessellateNurbsPatches(
  patches: NurbsSurfaceSet,
  segments: PatchResolution = 2,
  charts = false,
): NurbsMesh & { faceIds: number[] } {
  // The frozen module only understands a square grid. For automatic
  // previews its legacy policy stays within the same total mesh budget.
  if (!cadCandidateActive && segments === 'auto')
    segments = Math.min(16, Math.floor(Math.sqrt(5000 / Math.max(1, patches.patches.length))))
  const result = normalizePolygonMesh(
    callGeometryRust<NurbsMesh & { faceIds: number[] }>('nurbs_patches_tessellate', {
      patches,
      segments,
      ...(charts ? { charts: true } : {}),
    }),
  )
  if (charts) result.patchSegments = segments
  return result
}

export const meshToNurbsBrep = (mesh: PolygonMesh): NurbsBrep => callGeometryRust('mesh_to_nurbs_brep', { mesh })

export interface NurbsSurfaceSet {
  patches: NurbsSurface[]
  faceIds: number[]
}
