/** Display transport only. Rust restores the exact body and owns all sampling. */
import { callGeometryRust } from './kernel'
import type { BrepMesh } from './brep'
import { inspectPolygonMesh, normalizePolygonMesh, type PolygonMesh } from './polygon'

export interface ExactFullRoundDisplay extends Pick<BrepMesh, 'report' | 'faceIds'> {
  readonly representation: 'display-mesh'
  readonly sourceRepresentation: 'rational-brep'
  readonly displayVertices: number[]
  readonly displayIndices: number[]
  readonly mesh?: { positions: number[]; indices: number[] }
  readonly topologyFaceIds: string[]
  readonly surfaceArea: number
  /** Uniform sampling does not certify Hausdorff error or mass properties. */
  readonly geometricErrorCertified: false
}
export function prepareExactFullRoundDisplay(
  artifact: Readonly<Record<string, unknown>>,
  segments = 4,
  maxTriangles = 20_000,
): ExactFullRoundDisplay {
  return callGeometryRust('cad_full_round_exact_display', { artifact, segments, maxTriangles })
}

/** Solid needs indexed xyz coordinates. The renderer has six scalars
 * per triangle corner. Older kernels send only that interleaved buffer
 * and check the Float32 conversion for vertex collisions before sending. */
export function fullRoundMesh(display: ExactFullRoundDisplay): PolygonMesh {
  const { displayVertices: vertices, displayIndices: corners, mesh, report } = display
  if (mesh) {
    if (mesh.positions.length !== 3 * report.vertexCount || mesh.indices.length !== 3 * report.triangleCount)
      throw Error('Inconsistent Full Round mesh size.')
    return normalizePolygonMesh(mesh)
  }
  if (vertices.length % 6 || corners.length !== 3 * report.triangleCount)
    throw Error('Invalid Full Round display buffer.')
  const positions: number[] = [],
    indices: number[] = []
  const unique = new Map<string, number>()
  for (const i of corners) {
    if (!Number.isSafeInteger(i) || i < 0 || i >= vertices.length / 6) throw Error('Invalid Full Round corner.')
    const offset = 6 * i,
      x = vertices[offset]!,
      y = vertices[offset + 1]!,
      z = vertices[offset + 2]!
    const key = [x, y, z].join('/')
    let index = unique.get(key)
    if (index === undefined) {
      index = unique.size
      unique.set(key, index)
      positions.push(x, y, z)
    }
    indices.push(index)
  }
  const result = normalizePolygonMesh({ positions, indices })
  const check = inspectPolygonMesh(result)
  if (
    !check.closed ||
    check.degenerateTriangles ||
    check.orientationConflicts ||
    check.vertexCount !== report.vertexCount
  )
    throw Error('Cannot recover a closed Full Round display from the renderer data.')
  return result
}
