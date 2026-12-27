import type { MeshData } from '../core/mesh'
import type { PickHit } from './rendererContracts'
import { transformPoint, type Vec3 } from '../kernel/geometry/math3d'
export type FaceMesh = Pick<MeshData, 'faceIds' | 'vertices' | 'indices' | 'transform' | 'provenance'> & {
  nativeGeometry?: MeshData['nativeGeometry'] | undefined
  faceIdsAuthoritative?: boolean | undefined
}

const NATIVE_FACES = ['surface', 'brep', 'rational-brep', 'subdivision', 'patches']

/** The same native geometry in the same place: numbers of faces, edges and points stay valid. */
export function sameNativeGeometry(previous: FaceMesh, next: FaceMesh): boolean {
  const a = previous.nativeGeometry
  const b = next.nativeGeometry
  return (
    !!a &&
    !!b &&
    a.nodeId === b.nodeId &&
    a.kind === b.kind &&
    a.revision === b.revision &&
    previous.transform.every((value, index) => value === next.transform[index])
  )
}

/** Whether the face numbers of the display mesh are those of its native geometry. */
export const hasNativeFaces = (mesh: FaceMesh) =>
  !!mesh.faceIdsAuthoritative && !!mesh.nativeGeometry && NATIVE_FACES.includes(mesh.nativeGeometry.kind)

/** Re-anchor the selected native face on a new display tessellation.
 * Never reuse the old triangle index/barycentrics. A changed geometry needs
 * the lineage of its topology; see `nativeParts/follow.ts`.
 */
export function remapNativeFaceSelection(
  previous: FaceMesh,
  next: FaceMesh,
  hit: PickHit,
  nextIndex: number,
): PickHit | null {
  if (hit.faceId === null || !hasNativeFaces(previous) || !hasNativeFaces(next)) return null
  return sameNativeGeometry(previous, next) ? faceHit(next, nextIndex, hit.faceId) : null
}

/** The same part on another display level of the same mesh; a bare triangle has no counterpart there. */
export function hitOnNewLevel(mesh: FaceMesh, meshIndex: number, hit: PickHit): PickHit | null {
  if (hit.native) return hit
  return hit.faceId !== null && hasNativeFaces(mesh) ? faceHit(mesh, meshIndex, hit.faceId) : null
}

/** A hit in the middle of the first triangle of a face. */
export function faceHit(mesh: FaceMesh, meshIndex: number, faceId: number): PickHit | null {
  const triangleIndex = mesh.faceIds.indexOf(faceId)
  if (triangleIndex < 0) return null
  const points = [0, 1, 2].map(c => {
    const offset = mesh.indices[triangleIndex * 3 + c]! * 6
    return transformPoint(mesh.transform, [
      mesh.vertices[offset]!,
      mesh.vertices[offset + 1]!,
      mesh.vertices[offset + 2]!,
    ])
  })
  const u = points[1]!.map((v, i) => v - points[0]![i]!),
    v = points[2]!.map((v, i) => v - points[0]![i]!)
  const n = [u[1]! * v[2]! - u[2]! * v[1]!, u[2]! * v[0]! - u[0]! * v[2]!, u[0]! * v[1]! - u[1]! * v[0]!],
    length = Math.hypot(...n)
  if (!length) return null
  const run = mesh.provenance.find(r => r.triangleStart <= triangleIndex && triangleIndex < r.triangleEnd)
  return {
    meshIndex,
    triangleIndex,
    faceId,
    point: points[0]!.map((_, i) => (points[0]![i]! + points[1]![i]! + points[2]![i]!) / 3) as Vec3,
    normal: n.map(x => x / length) as Vec3,
    barycentric: [1 / 3, 1 / 3, 1 / 3],
    source: run?.source ?? null,
    backside: run?.backside ?? false,
  }
}
