import { smoothTriangleListInKernel } from './geometry/meshAnalysis'
import type { SolidTexture } from './solidTexture'

export interface SolidGpuBody {
  /** Identifies this body so a drag can move it without re-uploading the scene. */
  id: string
  /** Flat, non-indexed triangle list: xyz per vertex. */
  positions: Float32Array
  /** Smoothed vertex normals matching `positions`. */
  normals: Float32Array
  /** HSL hue per triangle (220 base, 266 selected, 190 hovered, 40 selected face, 0 invalid). */
  hues: Float32Array
  /** RGB color used when the triangle hue is negative. */
  color?: [number, number, number] | undefined
  metallic?: number | undefined
  /** Diagonal stripes over the color: material about to be removed, readable without the hue. */
  hatched?: boolean | undefined
  roughness?: number | undefined
  opacity?: number | undefined
  texture?: SolidTexture | undefined
}

/**
 * Expands an indexed mesh into a flat triangle list with crease-aware smoothed normals: normals of triangles
 * meeting at the same position are averaged only when they differ by less than `creaseDegrees`, so curved
 * faces shade smoothly while box edges stay sharp.
 */
export function smoothTriangleList(
  positions: ArrayLike<number>,
  indices: ArrayLike<number>,
  creaseDegrees = 40,
): { positions: Float32Array; normals: Float32Array } {
  const posArray =
    positions instanceof Float64Array || positions instanceof Float32Array ? positions : Float64Array.from(positions)
  const idxArray = indices instanceof Uint32Array ? indices : Uint32Array.from(indices)
  return smoothTriangleListInKernel(posArray, idxArray, Math.cos((creaseDegrees * Math.PI) / 180))
}
