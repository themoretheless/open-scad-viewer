import type { GeometryQuality } from '../../core/build'
import type { GeometryBuildPhase, GeometryCancelReason } from '../geometryWorkerProtocol'

export const QUALITIES = new Set<GeometryQuality>(['preview', 'full'])
export const PHASES = new Set<GeometryBuildPhase>(['queued', 'initializing', 'compiling', 'serializing', 'complete'])
export const CANCEL_REASONS = new Set<GeometryCancelReason>(['user', 'superseded', 'disposed', 'worker-restart'])
export const MESH_VERTEX_STRIDE = 6
export const BVH_LEAF_BIT = 0x80000000
export const BVH_LEAF_COUNT_MASK = 0x7fffffff
export const MAX_BVH_LEAF_SIZE = 64
export const GEOMETRY_WORKER_PAYLOAD_LIMITS = Object.freeze({
  meshes: 1_000,
  triangles: 750_000,
  bytes: 128 * 1024 * 1024,
  warnings: 32,
  warningCharacters: 512,
  errorNameCharacters: 128,
  errorMessageCharacters: 4_096,
  identityCharacters: 256,
  sourceLabelCharacters: 512,
  totalTextCharacters: 2 * 1024 * 1024,
})
