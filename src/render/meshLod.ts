/**
 * Per-mesh tessellation levels for the viewer. A mesh published with `lods`
 * keeps its published geometry as the base and switches its GPU buffers and
 * CPU views between the certified levels chosen by the native LOD selector.
 * Selection, visibility and transforms stay on the same GMesh; only the
 * geometry views, picking snapshot and edge buffer change.
 */
import type { MeshLodLevel } from '../core/mesh'
import type { NativePickingCache } from './nativePickingCache'
import type { GMesh } from './types'
import {
  boxProxiesOn,
  planDisplayCaps,
  type DisplayBudget,
  type LevelBuffers,
  type ProgressiveLevelStore,
} from './displayScheduler'
import { isDeferredLevel } from './deferredLevels'
import { pixelsPerUnit, selectSceneLods, type ViewerLodCamera, type ViewerLodPolicy } from './viewerLod'

export interface GMeshLodState {
  readonly levels: readonly MeshLodLevel[]
  /** Level currently bound to the mesh, or null while the base geometry is shown. */
  current: number | null
  readonly buffers: (LevelBuffers | null)[]
  readonly base: Pick<
    GMesh,
    'vb' | 'ib' | 'ic' | 'vertices' | 'indices' | 'edgeIndices' | 'faceIds' | 'bvh' | 'provenance'
  >
}

export const DEFAULT_MESH_LOD_POLICY: ViewerLodPolicy = { pixelBudget: 0.75, triangleBudget: 200_000, hysteresis: 1.5 }

export function createMeshLodState(
  mesh: GMesh,
  levels: readonly MeshLodLevel[] | undefined,
): GMeshLodState | undefined {
  if (!levels || levels.length < 2 || levels.length > 3) return undefined
  const { vb, ib, ic, vertices, indices, edgeIndices, faceIds, bvh, provenance } = mesh
  return {
    levels,
    current: null,
    buffers: levels.map(() => null),
    base: { vb, ib, ic, vertices, indices, edgeIndices, faceIds, bvh, provenance },
  }
}

/**
 * Bind `level` to `mesh`, uploading its buffers on first use. Returns false
 * when the mesh is already showing that level. The caller clears draw caches
 * and any triangle-level hit state, which no longer indexes this geometry.
 */
export function bindMeshLod(
  dev: GPUDevice,
  mesh: GMesh,
  level: number,
  nativePicking: NativePickingCache,
  shared?: LevelBuffers,
): boolean {
  const lod = mesh.lod
  if (!lod || lod.current === level || !lod.levels[level] || isDeferredLevel(lod.levels[level])) return false
  const data = lod.levels[level]
  if (isBaseLevel(lod, data)) return restoreBase(mesh, lod, level, nativePicking)
  // Shared buffers are owned by the display cache, not by this mesh.
  let buffers = shared ?? lod.buffers[level]
  if (!buffers) {
    const vb = dev.createBuffer({
      size: data.vertices.byteLength,
      usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST,
    })
    const ib = dev.createBuffer({
      size: data.indices.byteLength,
      usage: GPUBufferUsage.INDEX | GPUBufferUsage.COPY_DST,
    })
    dev.queue.writeBuffer(vb, 0, data.vertices)
    dev.queue.writeBuffer(ib, 0, data.indices)
    buffers = lod.buffers[level] = { vb, ib }
  }
  if (mesh.vb !== lod.base.vb) nativePicking.release(mesh.vb)
  // The edge buffer indexes the previous vertices; it is rebuilt on demand.
  if (mesh.edgeIB && !isBaseEdgeBuffer(mesh)) mesh.edgeIB.destroy()
  mesh.edgeIB = null
  mesh.edgeIC = 0
  mesh.vb = buffers.vb
  mesh.ib = buffers.ib
  mesh.ic = data.indices.length
  mesh.vertices = data.vertices
  mesh.indices = data.indices
  mesh.edgeIndices = data.edgeIndices
  mesh.faceIds = data.faceIds
  mesh.bvh = data.bvh
  mesh.provenance = data.provenance
  mesh.faceIndex = undefined
  lod.current = level
  return true
}

/** The base edge buffer may be shared with other instances of the same asset; leave it alive. */
function isBaseEdgeBuffer(mesh: GMesh): boolean {
  return !!mesh.lod && mesh.vb === mesh.lod.base.vb
}

/** A level that aliases the published geometry (lazily built LOD states use the base as their finest level). */
export const isBaseLevel = (lod: GMeshLodState, level: MeshLodLevel | undefined) =>
  !!level && level.vertices === lod.base.vertices && level.indices === lod.base.indices

/** Bind the published buffers again instead of uploading a copy of the base geometry. */
function restoreBase(
  mesh: GMesh,
  lod: GMeshLodState,
  level: number | null,
  nativePicking: NativePickingCache,
): boolean {
  if (mesh.vb !== lod.base.vb) {
    nativePicking.release(mesh.vb)
    mesh.edgeIB?.destroy()
    mesh.edgeIB = null
    mesh.edgeIC = 0
    Object.assign(mesh, lod.base)
    mesh.faceIndex = undefined
  }
  lod.current = level
  return true
}

/** Restore base views before destruction so shared-asset bookkeeping sees the published buffers. */
export function releaseMeshLod(mesh: GMesh, nativePicking: NativePickingCache): void {
  const lod = mesh.lod
  if (!lod) return
  restoreBase(mesh, lod, null, nativePicking)
  for (const buffers of lod.buffers) {
    buffers?.vb.destroy()
    buffers?.ib.destroy()
  }
  lod.buffers.fill(null)
}

export interface MeshLodDisplayOptions {
  /** Caps each mesh's finest level through `selectDisplayRepresentation`. */
  readonly budget?: DisplayBudget
  /** Uploads levels progressively and shares them by asset; without it levels upload synchronously. */
  readonly store?: ProgressiveLevelStore
}

/**
 * Evaluate every LOD mesh against the camera and bind the chosen levels.
 * Returns the meshes whose geometry changed.
 */
export function updateMeshLods(
  dev: GPUDevice,
  meshes: readonly GMesh[],
  camera: ViewerLodCamera,
  nativePicking: NativePickingCache,
  policy: ViewerLodPolicy = DEFAULT_MESH_LOD_POLICY,
  display: MeshLodDisplayOptions = {},
): GMesh[] {
  const changed: GMesh[] = []
  const plan = display.budget ? planDisplayCaps(meshes, camera, display.budget) : null
  const items = meshes.flatMap(mesh => (mesh.lod && mesh.visible ? [{ mesh, lod: mesh.lod }] : []))
  const selected = selectSceneLods(
    items.map(({ mesh, lod }) => ({
      levels: lod.levels,
      current: lod.current,
      // The bounds are in model units, which the transform stretches.
      pixelsPerUnit:
        pixelsPerUnit(camera, mesh.worldBounds.center, mesh.worldBounds.radius) * worldScale(mesh.transform),
    })),
    policy,
  )
  for (const [index, { mesh, lod }] of items.entries()) {
    const level = selected[index] ?? null
    // A refused ladder keeps the bound geometry, which is still a valid display.
    if (level === null) continue
    const entry = plan?.get(mesh)
    const target = Math.min(level, entry?.maxLevel ?? level)
    let rebound: boolean
    if (display.store && !isBaseLevel(lod, lod.levels[target])) {
      const resolved = display.store.resolve(dev, mesh, target)
      rebound = !!resolved && bindMeshLod(dev, mesh, resolved.level, nativePicking, resolved.buffers)
    } else rebound = bindMeshLod(dev, mesh, target, nativePicking)
    // The frame encoder and the box layer read this every frame; it is not a geometry change.
    mesh.displayBox = boxProxiesOn(display.budget) && entry?.representation === 'bounding-box'
    if (rebound) changed.push(mesh)
  }
  display.store?.setBound(meshes)
  return changed
}

/** Largest axis scale of a row-major affine transform; model-space bounds grow by it in world space. */
export function worldScale(transform: Float32Array): number {
  let scale = 0
  for (let column = 0; column < 3; column++) {
    scale = Math.max(scale, Math.hypot(transform[column]!, transform[4 + column]!, transform[8 + column]!))
  }
  return scale > 0 && Number.isFinite(scale) ? scale : 1
}
