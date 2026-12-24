/**
 * Runs the display level plan of the recording renderer the way the WebGPU
 * renderer does: the same `MeshDisplayController` stages the same `GMesh`
 * records, only the device keeps buffer sizes instead of memory. After every
 * frame `state` tells what was planned, what is bound and what a frame would
 * draw, and `problems` lists every place where the two part.
 */
import type { MeshData } from '../core/mesh'
import type { DisplayRepresentation } from '../kernel/geometry/displayPolicy'
import { boxProxiesOn, planDisplayCaps, type DisplayBudget } from './displayScheduler'
import { GpuResidencyCache } from './gpuResidencyCache'
import { combineBounds, measureMeshBounds, type MeshBoundsCache } from './meshBounds'
import { destroySceneMeshes, stageSceneMeshes } from './meshBufferManager'
import { MeshDisplayController } from './meshDisplayController'
import type { NativePickingCache } from './nativePickingCache'
import { OBJECT_UNIFORM_LAYOUT } from './shaders'
import type { Bounds, GMesh } from './types'
import type { ViewerLodCamera } from './viewerLod'

export interface RecordedMeshLevel {
  readonly mesh: number
  readonly planned: DisplayRepresentation
  /** Finest level the plan allows, coarse to fine. */
  readonly maxLevel: number
  /** Level on screen; null while the published geometry is shown. */
  readonly bound: number | null
  readonly levels: readonly number[]
  readonly boxed: boolean
  /** Triangles one frame draws for the mesh; a box draws none. */
  readonly triangles: number
}
export interface RecordedLevelState {
  /** Meshes that have levels to choose from. */
  readonly meshes: readonly RecordedMeshLevel[]
  readonly drawnTriangles: number
  readonly publishedTriangles: number
  readonly boxes: number
  /** Bytes of the buffers that are alive on the device. */
  readonly bufferBytes: number
  /** Bytes held for levels, which the budget limits. */
  readonly levelBytes: number
  readonly budgetBytes: number
  /** Where the frame does not do what the plan says; empty when it does. */
  readonly problems: readonly string[]
}

interface SizedBuffer {
  size: number
  alive: boolean
}

/** A device that remembers which buffers live and what was written into them. */
class CountingDevice {
  bytes = 0
  private readonly written = new WeakMap<object, ArrayBufferView>()
  readonly device = {
    limits: { maxBufferSize: 1 << 30 },
    createBuffer: ({ size }: { size: number }) => {
      this.bytes += size
      const buffer: SizedBuffer & { destroy(): void } = {
        size,
        alive: true,
        destroy: () => {
          if (buffer.alive) this.bytes -= size
          buffer.alive = false
        },
      }
      return buffer
    },
    createBindGroup: () => ({}),
    queue: {
      writeBuffer: (buffer: object, _offset: number, data: ArrayBufferView) => {
        this.written.set(buffer, data)
      },
    },
  } as unknown as GPUDevice
  holds(buffer: GPUBuffer, data: ArrayBufferView) {
    return (buffer as unknown as SizedBuffer).alive && this.written.get(buffer) === data
  }
}

const picking = { release() {}, query: () => null } as unknown as NativePickingCache
const triangles = (mesh: { indices: Uint32Array }) => Math.floor(mesh.indices.length / 3)

export class RecordingLevels {
  private readonly gpu = new CountingDevice()
  private readonly display: MeshDisplayController
  private readonly bounds: MeshBoundsCache = new Map()
  private residency: GpuResidencyCache
  private meshes: GMesh[] = []
  private published: number[] = []
  private epoch = 0
  private camera: ViewerLodCamera | null = null
  private refused = ''

  constructor(requestRender: () => void, controller?: MeshDisplayController) {
    this.display = controller ?? new MeshDisplayController(requestRender)
    this.residency = new GpuResidencyCache(this.display.displayBudget.budgetBytes)
  }

  /** A scene the WebGPU renderer would refuse leaves the previous one on screen and is reported. */
  stage(meshes: readonly MeshData[]) {
    this.refused = ''
    try {
      this.replace(meshes)
    } catch (error) {
      this.refused = `scene refused: ${error instanceof Error ? error.message : String(error)}`
    }
  }

  private replace(meshes: readonly MeshData[]) {
    const staged = stageSceneMeshes(meshes, {
      dev: this.gpu.device,
      previous: this.meshes,
      animate: false,
      displayMode: 'shaded',
      defaultShadingModel: 'phong',
      defaultMaterial: { baseColor: [1, 1, 1], metallic: 0, roughness: 1, emissive: [0, 0, 0], alpha: 1 },
      objBGL: {} as GPUBindGroupLayout,
      morphDummyVB: null,
      objectUniformScratch: new Float32Array(OBJECT_UNIFORM_LAYOUT.bytes / 4),
      nativePicking: picking,
      measureMeshBounds: (asset, vertices, transform) => measureMeshBounds(this.bounds, asset, vertices, transform),
    })
    destroySceneMeshes(this.meshes, picking, staged.retainedGeometryBuffers)
    this.epoch++
    this.meshes = staged.next
    this.published = staged.next.map(triangles)
  }

  /** Box of one mesh, or of the whole scene. */
  boundsOf(index: number | null): Bounds | null {
    if (index !== null) return this.meshes[index]?.worldBounds ?? null
    return combineBounds(this.meshes.map(mesh => mesh.worldBounds))
  }

  setBudget(budget: DisplayBudget) {
    if (this.display.setBudget(budget)) this.residency.setBudget(budget.budgetBytes)
  }

  frame(camera: ViewerLodCamera, visible: (index: number) => boolean) {
    this.camera = camera
    this.meshes.forEach((mesh, index) => (mesh.visible = visible(index)))
    this.display.update({
      dev: this.gpu.device,
      meshes: this.meshes,
      camera,
      selectionKey: JSON.stringify([camera, this.epoch, this.meshes.map(mesh => mesh.visible)]),
      sceneEpoch: this.epoch,
      residency: this.residency,
      nativePicking: picking,
      drawable: visible,
    })
  }

  get state(): RecordedLevelState {
    const budget = this.display.displayBudget
    const plan = this.camera ? planDisplayCaps(this.meshes, this.camera, budget) : new Map<GMesh, never>()
    const problems: string[] = this.refused ? [this.refused] : []
    const meshes: RecordedMeshLevel[] = []
    let drawnTriangles = 0
    let boxes = 0
    this.meshes.forEach((mesh, index) => {
      if (!mesh.visible) return
      const boxed = !!mesh.displayBox
      if (boxed) boxes++
      else drawnTriangles += mesh.ic / 3
      // Whatever is drawn must be the arrays the pick and the hover read.
      if (!this.gpu.holds(mesh.vb, mesh.vertices) || !this.gpu.holds(mesh.ib, mesh.indices))
        problems.push(`mesh ${index}: the buffers do not hold the geometry on screen`)
      if (mesh.ic !== mesh.indices.length) problems.push(`mesh ${index}: draws ${mesh.ic} of ${mesh.indices.length}`)
      const entry = plan.get(mesh)
      if (!entry || !mesh.lod) return
      const { current, levels } = mesh.lod
      if (current !== null && current > entry.maxLevel)
        problems.push(`mesh ${index}: shows level ${current}, the plan stops at ${entry.maxLevel}`)
      if (current !== null && mesh.indices !== levels[current]!.indices)
        problems.push(`mesh ${index}: says level ${current} but shows other geometry`)
      if (boxed !== (boxProxiesOn(budget) && entry.representation === 'bounding-box'))
        problems.push(`mesh ${index}: ${boxed ? 'is a box' : 'is not a box'}, the plan says ${entry.representation}`)
      meshes.push({
        mesh: index,
        planned: entry.representation,
        maxLevel: entry.maxLevel,
        bound: current,
        levels: levels.map(level => level.triangleCount),
        boxed,
        triangles: boxed ? 0 : mesh.ic / 3,
      })
    })
    if (boxes !== this.display.boxes.boxCount)
      problems.push(`${boxes} meshes are boxes, the box layer draws ${this.display.boxes.boxCount}`)
    const levelBytes = this.residency.lru.bytes
    return {
      meshes,
      drawnTriangles,
      publishedTriangles: this.published.reduce((sum, count, i) => sum + (this.meshes[i]!.visible ? count : 0), 0),
      boxes,
      bufferBytes: this.gpu.bytes,
      levelBytes,
      budgetBytes: budget.budgetBytes,
      problems,
    }
  }

  dispose() {
    destroySceneMeshes(this.meshes, picking)
    this.meshes = []
    this.published = []
    this.display.dispose()
  }
}
