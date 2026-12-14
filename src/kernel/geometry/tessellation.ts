/** Compatibility API over the independent Rust polygon library and NURBS adapter. */
import type { NurbsSurface } from '../nurbsSurface'
import { callGeometryRust } from './kernel'
import {
  inspectPolygonMesh,
  thickenPolygonMesh,
  exportPolygonStl,
  normalizePolygonMesh,
  type PolygonBuild,
} from './polygon'

export type NurbsUV = number[]
export type NurbsTrim = { outer: NurbsUV[]; holes?: NurbsUV[][] }
export type PatchResolution = number | [number, number] | 'auto'
export type NurbsPatchChart = {
  segments?: [number, number]
  flippedForClosure?: boolean
  indices: ArrayLike<number>
  uv: ArrayLike<number>
  seams: { u: boolean; v: boolean }
}
export type NurbsMesh = PolygonBuild & {
  faceIds?: number[]
  sharedPatchVertices?: true
  /** Disjoint pre-weld charts, one per patch in definition order. */
  charts?: NurbsPatchChart[]
  patchSegments?: PatchResolution
}
export type NurbsTessellationOptions = { segmentsU: number; segmentsV: number; trim?: NurbsTrim; maxTriangles?: number }

export function tessellateNurbsSurface(surface: NurbsSurface, options: NurbsTessellationOptions): NurbsMesh {
  return normalizePolygonMesh(callGeometryRust('surface_tessellate', { surface, options }))
}
export function inspectNurbsMesh(positions: ArrayLike<number>, indices: ArrayLike<number>): NurbsMesh['report'] {
  return { ...inspectPolygonMesh(normalizePolygonMesh({ positions, indices })), construction: 'sampled_surface' }
}
export function thickenNurbsMesh(mesh: NurbsMesh, vector: number[]): NurbsMesh {
  const result = thickenPolygonMesh(mesh, vector)
  return {
    ...result,
    report: {
      ...result.report,
      construction: 'fixed_vector_thickening',
      sampledDeviationMm: mesh.report.sampledDeviationMm,
    },
  }
}
export function exportNurbsStl(mesh: NurbsMesh): string {
  try {
    return exportPolygonStl(mesh)
  } catch (error) {
    // Preserve the requested ASCII encoding and original geometry. The
    // binary writer checks the mesh again at its stored float32 precision.
    if (error instanceof Error && error.message === 'STL export exceeds 4 MiB.')
      error.message += ' Choose stl_binary for a compact mesh or lower the tessellation resolution.'
    throw error
  }
}
