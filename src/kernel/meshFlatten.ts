import { extractPositions, type MeshData } from '../core/mesh'

import { callGeometryRust } from './geometry/kernel'
import { normalizePolygonMesh, type PolygonMesh } from './geometry/polygon'

/** Rust owns placement, reflected winding and exact-coordinate welding. Where a closed
 * surface only touches itself, the passes of the contact keep their own vertices.
 * The normals of the scene stay here: a mesh of the largest size fits one request only
 * without them. The decoded plain-array response is boxed into typed views once, here,
 * and flows into DirectBody.mesh as the canonical PolygonMesh representation. */
export function flattenGroupGeometry(
  meshes: readonly Pick<MeshData, 'vertices' | 'indices' | 'transform'>[],
): PolygonMesh {
  return normalizePolygonMesh(
    callGeometryRust<PolygonMesh>('scene_flatten', {
      meshes: meshes.map(mesh => ({
        positions: extractPositions(mesh.vertices),
        indices: mesh.indices,
        transform: mesh.transform,
      })),
    }),
  )
}
/** A body record for the direct-modeling document, from scene mesh data. */
export function sceneBody(mesh: MeshData, index: number) {
  const m = flattenGroupGeometry([mesh])
  return { id: String(index), name: `Body ${index + 1}`, mesh: { positions: m.positions, indices: m.indices } }
}
