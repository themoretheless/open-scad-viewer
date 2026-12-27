import type { NativeGeometryArtifact } from './nativeGeometry'

/**
 * Presentation material payload carried by a mesh publication. Structurally
 * compatible with the renderer's MaterialDef; defined here so core geometry
 * types never import from the services layer (see the boundary test).
 */
export interface MeshMaterial {
  id: string
  name: string
  baseColor: [number, number, number]
  metallic: number
  roughness: number
  emissive: [number, number, number]
  shadingModel: 'phong' | 'pbr' | 'matcap' | 'toon' | 'unlit'
  /** Optional opacity multiplier; below 1 routes the mesh to the transparent pass. */
  alpha?: number
}
/** Stable identity of a static geometry operation in the parsed source tree. */
export type SourceOperationId = `op:${string}`

/** Stable identity of one evaluated operation instance in the scene. */
export type SceneEntityId = `entity:${string}`

export interface MeshSourceReference {
  /** Legacy source-selection key. Prefer operationId/instanceId for identity. */
  id: number
  /** Static operation identity; stable across whitespace, quality and unrelated sibling edits. */
  operationId?: SourceOperationId
  /** Evaluated instance identity; distinguishes module calls and loop iterations. */
  instanceId?: SceneEntityId
  originalId: number
  start: number
  end: number
  label: string
}

export interface MeshProvenanceRun {
  triangleStart: number
  triangleEnd: number
  source: MeshSourceReference | null
  backside: boolean
}

/** Compact, transferable triangle hierarchy used for CPU picking. */
export interface MeshBvh {
  readonly version: 1
  readonly vertexStride: number
  readonly leafSize: number
  readonly nodeCount: number
  readonly bounds: Float32Array
  readonly nodes: Uint32Array
  readonly triangles: Uint32Array
}

export interface MeshTopologyDiagnostics {
  boundary: number
  crease: number
  nonManifold: number
  degenerate: number
}

/** Renderer-neutral output of a geometry build. */
export interface MeshData {
  /** Native source snapshot; render vertices are not its authority. */
  nativeGeometry?: NativeGeometryArtifact
  /** Stable identity for this evaluated scene entity, independent of tessellation quality. */
  entityId?: SceneEntityId
  /** Verified identity of the exact vertex/index payload, independent of entity presentation. */
  geometryAssetId?: `asset:${string}`
  /** Interleaved position(3) + normal(3). */
  vertices: Float32Array
  indices: Uint32Array
  bvh: MeshBvh
  edgeIndices: Uint32Array
  color: [number, number, number, number]
  /**
   * Optional presentation material: selects the mesh shading model and fills
   * the Obj material tail (baseColor/metallic/emissive/roughness). Absent
   * means the legacy Phong look with identity material defaults.
   */
  material?: MeshMaterial
  /** Row-major affine transform. */
  transform: Float32Array
  /** Manifold coplanar-face identifier for every triangle. */
  faceIds: Uint32Array
  /** True when IDs refer to authored surfaces/B-rep faces rather than mesh facets. */
  faceIdsAuthoritative?: boolean
  /** Connected selection patches have already been computed from display coordinates. */
  faceIdsInferred?: boolean
  /** Compact triangle runs mapped back to the source operation that created them. */
  provenance: MeshProvenanceRun[]
  topology: MeshTopologyDiagnostics
  /**
   * Optional coarse-to-fine display levels with certified geometric error
   * bounds; the viewer swaps among them by screen size. The published
   * geometry above stays the base shown before the first selection.
   */
  lods?: readonly MeshLodLevel[]
}

/** One display level of a mesh, in the mesh's local coordinates. */
export interface MeshLodLevel {
  vertices: Float32Array
  indices: Uint32Array
  edgeIndices: Uint32Array
  faceIds: Uint32Array
  bvh: MeshBvh
  provenance: MeshProvenanceRun[]
  triangleCount: number
  /** Certified two-sided deviation from the exact surface, model units. */
  errorUpper: number
}

/**
 * Return every transferable buffer owned by a mesh publication exactly once.
 * SharedArrayBuffer-backed views are intentionally omitted because they cannot
 * appear in a postMessage transfer list.
 */
export function meshTransferables(meshes: readonly MeshData[]): ArrayBuffer[] {
  const buffers = new Set<ArrayBuffer>()
  const add = (buffer: ArrayBufferLike) => {
    if (buffer instanceof ArrayBuffer) buffers.add(buffer)
  }

  for (const mesh of meshes) {
    add(mesh.vertices.buffer)
    add(mesh.indices.buffer)
    add(mesh.edgeIndices.buffer)
    add(mesh.transform.buffer)
    add(mesh.faceIds.buffer)
    add(mesh.bvh.bounds.buffer)
    add(mesh.bvh.nodes.buffer)
    add(mesh.bvh.triangles.buffer)
    for (const level of mesh.lods ?? []) {
      add(level.vertices.buffer)
      add(level.indices.buffer)
      add(level.edgeIndices.buffer)
      add(level.faceIds.buffer)
      add(level.bvh.bounds.buffer)
      add(level.bvh.nodes.buffer)
      add(level.bvh.triangles.buffer)
    }
  }

  return [...buffers]
}

/** Positions-only (stride 3) copy of an interleaved position+normal vertex array. */
export function extractPositions(vertices: Float32Array): Float32Array {
  const positions = new Float32Array(vertices.length / 2)
  for (let source = 0, target = 0; source < vertices.length; source += 6, target += 3) {
    positions[target] = vertices[source]!
    positions[target + 1] = vertices[source + 1]!
    positions[target + 2] = vertices[source + 2]!
  }
  return positions
}
