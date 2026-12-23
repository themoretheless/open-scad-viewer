import type { TransparentBsp } from '../render/transparentBsp'
import {
  getAntiAliasingMode,
  GpuAntiAliasingPass,
  resolveAntiAliasingSpec,
  subscribeAntiAliasingMode,
  type AntiAliasingMode,
} from '../render/antiAliasing'
import type { SolidGpuBody } from './solidGpuMesh'
export { smoothTriangleList, type SolidGpuBody } from './solidGpuMesh'
/**
 * Smooth GPU display for the Solid workspace.
 *
 * The Solid 3D pane is an SVG whose camera is a pure rotation (`projectDirectPoint`) followed by a square
 * `viewBox`. This layer draws the same bodies with WebGPU underneath that SVG using an identical mapping, so the
 * SVG keeps picking, gizmos and previews while the surfaces get dense tessellation and per-pixel shading.
 */
import { solidRotationColumns, type SolidGpuView } from './solidGpuCamera'
import { solidGpuPipelineFactory } from './solidGpuPipeline'
import { buildSolidTransparentBsp } from './solidGpuTransparency'
export { solidRotationColumns, type SolidGpuView } from './solidGpuCamera'

const scratchRotation = new Float32Array(12)
const scratchUniforms = new Float32Array(20)

export function isSolidGpuSupported(): boolean {
  return typeof navigator !== 'undefined' && 'gpu' in navigator && !!navigator.gpu
}

export class SolidGpuLayer {
  private device: GPUDevice | null = null
  private context: GPUCanvasContext | null = null
  private pipeline: GPURenderPipeline | null = null
  private transparentPipeline: GPURenderPipeline | null = null
  private transparentBindGroup: GPUBindGroup | null = null
  private transparentVertices: GPUBuffer | null = null
  private transparentTree: TransparentBsp | null = null
  private transparentData: Float32Array | null = null
  private transparentDirection: number[] | null = null
  private opaqueCount = 0
  private transparentTriangles: Array<{ first: number; body: string }> = []
  private transparentBodyIds = new Set<string>()
  private dragOffsets = new Map<string, readonly [number, number, number]>()
  private uniformBuffer: GPUBuffer | null = null
  private pixelRatio = 1
  private bindGroup: GPUBindGroup | null = null
  private vertexBuffer: GPUBuffer | null = null
  private vertexCount = 0
  private packed: Float32Array | null = null
  private lastDrawMs = 0
  private lastDrawCalls = 0
  private lastTriangleCount = 0
  private deviceLost = false
  get drawMs(): number {
    return this.lastDrawMs
  }
  getFrameDiagnostics(): { drawMs: number; drawCalls: number; triangles: number; deviceLost: boolean } {
    return {
      drawMs: this.lastDrawMs,
      drawCalls: this.lastDrawCalls,
      triangles: this.lastTriangleCount,
      deviceLost: this.deviceLost,
    }
  }
  private ranges = new Map<string, { start: number; count: number }>()
  private depth: GPUTexture | null = null
  private depthView: GPUTextureView | null = null
  private depthSampleCount: 1 | 4 = 1
  private pipelineSampleCount: 1 | 4 = 1
  private makePipeline: ((transparent: boolean, sampleCount?: 1 | 4) => GPURenderPipeline) | null = null
  private antiAliasingMode: AntiAliasingMode = getAntiAliasingMode()
  private readonly antiAliasingPass = new GpuAntiAliasingPass()
  private unsubscribeAA: (() => void) | null = null
  private dragScratch: Float32Array | null = null
  private format: GPUTextureFormat = 'bgra8unorm'
  private view: SolidGpuView = { camera: { yaw: 0, pitch: 0 }, viewBox: [-80, -80, 160] }
  private frame = 0
  private disposed = false

  constructor(
    private readonly canvas: HTMLCanvasElement,
    private readonly onUnavailable?: () => void,
    private readonly onTransparencyLimit?: (limited: boolean) => void,
  ) {}

  private fail(reason: unknown = 'WebGPU unavailable'): void {
    if (this.disposed) return
    this.canvas.setAttribute?.('data-gpu-error', reason instanceof Error ? reason.message : String(reason))
    this.destroy()
    this.onUnavailable?.()
  }

  async init(): Promise<boolean> {
    if (!isSolidGpuSupported()) return false
    try {
      const adapter = await navigator.gpu.requestAdapter()
      if (!adapter || this.disposed) return false
      const device = await adapter.requestDevice()
      if (this.disposed) {
        device.destroy()
        return false
      }
      this.device = device
      const context = this.canvas.getContext('webgpu')
      if (!context) {
        this.destroy()
        return false
      }
      this.context = context
      this.format = navigator.gpu.getPreferredCanvasFormat()
      context.configure({ device, format: this.format, alphaMode: 'premultiplied' })
      this.antiAliasingMode = getAntiAliasingMode()
      const sc = resolveAntiAliasingSpec(this.antiAliasingMode).sampleCount
      const makePipeline = solidGpuPipelineFactory(device, this.format)
      this.makePipeline = makePipeline
      this.pipelineSampleCount = sc
      this.pipeline = makePipeline(false, sc)
      this.transparentPipeline = makePipeline(true, sc)
      this.uniformBuffer = device.createBuffer({
        size: 48 + 16 + 16,
        usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST,
      })
      this.bindGroup = device.createBindGroup({
        layout: this.pipeline.getBindGroupLayout(0),
        entries: [{ binding: 0, resource: { buffer: this.uniformBuffer } }],
      })
      this.transparentBindGroup = device.createBindGroup({
        layout: this.transparentPipeline.getBindGroupLayout(0),
        entries: [{ binding: 0, resource: { buffer: this.uniformBuffer } }],
      })
      this.unsubscribeAA = subscribeAntiAliasingMode(mode => this.setAntiAliasingMode(mode))
      this.deviceLost = false
      device.lost
        .then(info => {
          this.deviceLost = true
          this.fail(info?.message ?? 'WebGPU device lost')
        })
        .catch(error => {
          this.deviceLost = true
          this.fail(error)
        })
      device.addEventListener('uncapturederror', event => this.fail(event.error))
      this.device = device
      this.context = context
      return true
    } catch {
      this.destroy()
      return false
    }
  }

  get ready(): boolean {
    return !!this.device && !!this.pipeline
  }

  setBodies(bodies: readonly SolidGpuBody[]): void {
    try {
      this.uploadBodies(bodies)
    } catch (error) {
      this.fail(error)
    }
  }
  private uploadBodies(bodies: readonly SolidGpuBody[]): void {
    const device = this.device
    if (!device) return
    let total = 0
    for (const body of bodies) {
      const opacity = body.opacity ?? 1
      if (!Number.isFinite(opacity) || opacity < 0 || opacity > 1) throw Error('Invalid material opacity')
      total += body.positions.length / 3
    }
    const data = new Float32Array(total * 13)
    this.opaqueCount = 0
    this.transparentTriangles = []
    this.transparentBodyIds.clear()
    this.dragOffsets.clear()
    this.onTransparencyLimit?.(false)
    const ordered: SolidGpuBody[] = []
    for (let i = 0; i < bodies.length; i++) {
      const b = bodies[i]!
      if ((b.opacity ?? 1) >= 1) ordered.push(b)
    }
    for (let i = 0; i < bodies.length; i++) {
      const b = bodies[i]!
      const op = b.opacity ?? 1
      if (op > 0 && op < 1) ordered.push(b)
    }
    this.ranges = new Map()
    let offset = 0
    for (const body of ordered) {
      const count = body.positions.length / 3
      this.ranges.set(body.id, { start: offset / 13, count })
      const alpha = body.opacity ?? 1
      if (!Number.isFinite(alpha) || alpha < 0 || alpha > 1) throw Error('Invalid material opacity')
      if (alpha === 1) this.opaqueCount += count
      else if (alpha > 0) {
        this.transparentBodyIds.add(body.id)
        for (let i = 0; i < count; i += 3) {
          this.transparentTriangles.push({ first: offset / 13 + i, body: body.id })
        }
      }
      const c0 = body.color ? body.color[0] : 1
      const c1 = body.color ? body.color[1] : 1
      const c2 = body.color ? body.color[2] : 1
      // The shader reads a negative metallic value as the hatch flag; hatched bodies are not metal.
      const met = body.hatched ? -1 : (body.metallic ?? 0)
      const rough = body.roughness ?? (body.metallic !== undefined ? 0.5 : -1)
      for (let i = 0; i < count; i++) {
        const pIdx = i * 3
        data[offset++] = body.positions[pIdx]!
        data[offset++] = body.positions[pIdx + 1]!
        data[offset++] = body.positions[pIdx + 2]!
        data[offset++] = body.normals[pIdx]!
        data[offset++] = body.normals[pIdx + 1]!
        data[offset++] = body.normals[pIdx + 2]!
        data[offset++] = body.hues[(i / 3) | 0]!
        data[offset++] = c0
        data[offset++] = c1
        data[offset++] = c2
        data[offset++] = met
        data[offset++] = rough
        data[offset++] = alpha
      }
    }
    this.vertexBuffer?.destroy()
    this.transparentVertices?.destroy()
    this.transparentVertices = null

    this.vertexBuffer = null
    this.vertexCount = total
    this.packed = data
    try {
      this.rebuildTransparency()
    } catch (error) {
      this.fail(error)
      return
    }
    if (total === 0) {
      this.requestFrame()
      return
    }
    this.vertexBuffer = device.createBuffer({
      size: Math.max(48, data.byteLength),
      usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST,
    })
    device.queue.writeBuffer(this.vertexBuffer, 0, data)
    this.requestFrame()
  }

  /** Translates already-uploaded bodies in place without rebuilding the scene. */
  setDragOffset(ids: readonly string[], delta: readonly [number, number, number]): void {
    const device = this.device,
      buffer = this.vertexBuffer,
      packed = this.packed
    if (!device || !buffer || !packed) return
    const dx = delta[0],
      dy = delta[1],
      dz = delta[2]
    const deltaCopy: readonly [number, number, number] = [dx, dy, dz]
    let touchedTransparent = false
    for (const id of ids) {
      const range = this.ranges.get(id)
      if (!range) continue
      if (this.transparentBodyIds.has(id)) touchedTransparent = true
      this.dragOffsets.set(id, deltaCopy)
      const needed = range.count * 13
      if (!this.dragScratch || this.dragScratch.length < needed) {
        this.dragScratch = new Float32Array(needed)
      }
      const slice = this.dragScratch.length === needed ? this.dragScratch : this.dragScratch.subarray(0, needed)
      for (let i = 0; i < range.count; i++) {
        const from = (range.start + i) * 13,
          to = i * 13
        slice[to] = packed[from]! + dx
        slice[to + 1] = packed[from + 1]! + dy
        slice[to + 2] = packed[from + 2]! + dz
        for (let k = 3; k < 13; k++) slice[to + k] = packed[from + k]!
      }
      device.queue.writeBuffer(buffer, range.start * 13 * 4, slice)
    }
    if (touchedTransparent) {
      try {
        this.rebuildTransparency()
      } catch (error) {
        this.fail(error)
        return
      }
    }
    this.requestFrame()
  }

  private rebuildTransparency(): void {
    this.transparentVertices?.destroy()
    this.transparentDirection = null
    const built = buildSolidTransparentBsp({
      device: this.device,
      packed: this.packed,
      transparentTriangles: this.transparentTriangles,
      dragOffsets: this.dragOffsets,
      ranges: this.ranges,
      vertexBuffer: this.vertexBuffer,
      onTransparencyLimit: this.onTransparencyLimit,
      onPromotedOpaque: added => {
        this.opaqueCount += added
      },
    })
    this.transparentTree = built.tree
    this.transparentData = built.data
    this.transparentVertices = built.buffer
  }

  setAntiAliasingMode(mode: AntiAliasingMode): void {
    if (this.antiAliasingMode === mode) return
    this.antiAliasingMode = mode
    this.requestFrame()
  }

  setView(view: SolidGpuView): void {
    this.view = { camera: { ...view.camera }, viewBox: [...view.viewBox] as [number, number, number] }
    this.requestFrame()
  }

  resize(width: number, height: number, ratio = 1): void {
    this.pixelRatio = ratio
    const w = Math.max(1, Math.round(width * ratio)),
      h = Math.max(1, Math.round(height * ratio))
    if (this.canvas.width !== w || this.canvas.height !== h) {
      this.canvas.width = w
      this.canvas.height = h
      this.depth?.destroy()
      this.depth = null
      this.depthView = null
      this.antiAliasingPass.releaseTargets()
    }
    this.requestFrame()
  }

  requestFrame(): void {
    if (this.frame || this.disposed) return
    this.frame = requestAnimationFrame(() => {
      this.frame = 0
      try {
        this.render()
      } catch (error) {
        this.fail(error)
      }
    })
  }

  private render(): void {
    const device = this.device,
      context = this.context
    if (this.deviceLost || !device || !context || !this.pipeline || !this.uniformBuffer || !this.bindGroup) return
    const width = this.canvas.width,
      height = this.canvas.height
    const sc = resolveAntiAliasingSpec(this.antiAliasingMode).sampleCount
    if (this.pipelineSampleCount !== sc && this.makePipeline) {
      this.pipeline = this.makePipeline(false, sc)
      this.transparentPipeline = this.makePipeline(true, sc)
      this.bindGroup = device.createBindGroup({
        layout: this.pipeline.getBindGroupLayout(0),
        entries: [{ binding: 0, resource: { buffer: this.uniformBuffer } }],
      })
      this.transparentBindGroup = device.createBindGroup({
        layout: this.transparentPipeline.getBindGroupLayout(0),
        entries: [{ binding: 0, resource: { buffer: this.uniformBuffer } }],
      })
      this.pipelineSampleCount = sc
    }
    const pipeline = this.pipeline!
    if (!this.depth || !this.depthView || this.depthSampleCount !== sc) {
      this.depth?.destroy()
      this.depth = device.createTexture({
        size: [width, height],
        format: 'depth24plus',
        usage: GPUTextureUsage.RENDER_ATTACHMENT,
        ...(sc > 1 ? { sampleCount: sc } : {}),
      })
      this.depthView = this.depth.createView()
      this.depthSampleCount = sc
    }
    const [vx, vy, size] = this.view.viewBox
    const rotation = solidRotationColumns(this.view.camera, scratchRotation)
    const uniforms = scratchUniforms
    uniforms.set(rotation, 0)
    uniforms[12] = vx
    uniforms[13] = vy
    uniforms[14] = size
    uniforms[15] = Math.max(size, 1) * 16
    uniforms[16] = width
    uniforms[17] = height
    uniforms[18] = this.pixelRatio
    uniforms[19] = 0
    device.queue.writeBuffer(this.uniformBuffer, 0, uniforms)
    const swapchainView = context.getCurrentTexture().createView()
    const aa =
      this.antiAliasingMode !== 'off'
        ? this.antiAliasingPass.prepare(device, this.format, width, height, this.antiAliasingMode, swapchainView)
        : null
    const encoder = device.createCommandEncoder()
    const pass = encoder.beginRenderPass({
      colorAttachments: [
        {
          view: aa ? aa.colorView : swapchainView,
          ...(aa?.resolveTarget ? { resolveTarget: aa.resolveTarget } : {}),
          clearValue: { r: 0, g: 0, b: 0, a: 0 },
          loadOp: 'clear',
          storeOp: sc > 1 ? 'discard' : 'store',
        },
      ],
      depthStencilAttachment: { view: this.depthView, depthClearValue: 1, depthLoadOp: 'clear', depthStoreOp: 'store' },
    })
    let drawCalls = 0
    let triangles = 0
    if (this.vertexBuffer && this.vertexCount) {
      pass.setPipeline(pipeline)
      pass.setBindGroup(0, this.bindGroup)
      pass.setVertexBuffer(0, this.vertexBuffer)
      pass.draw(this.opaqueCount)
      drawCalls++
      triangles += (this.opaqueCount / 3) | 0
      if (this.transparentVertices && this.transparentPipeline && this.transparentBindGroup) {
        const direction = [rotation[2]!, rotation[6]!, rotation[10]!] as [number, number, number]
        if (
          !this.transparentDirection ||
          direction[0] !== this.transparentDirection[0] ||
          direction[1] !== this.transparentDirection[1] ||
          direction[2] !== this.transparentDirection[2]
        ) {
          this.transparentTree!.writeOrdered(direction, this.transparentData!)
          device.queue.writeBuffer(this.transparentVertices, 0, this.transparentData!)
          this.transparentDirection = direction
        }
        pass.setPipeline(this.transparentPipeline)
        pass.setBindGroup(0, this.transparentBindGroup)
        pass.setVertexBuffer(0, this.transparentVertices)
        pass.draw(this.transparentTree!.fragmentCount * 3)
        drawCalls++
        triangles += this.transparentTree!.fragmentCount
      }
    }
    pass.end()
    if (aa?.fxaa) {
      this.antiAliasingPass.encodeFxaa(encoder, swapchainView)
    }
    this.lastDrawCalls = drawCalls
    this.lastTriangleCount = triangles
    const drawStarted = performance.now()
    device.queue.submit([encoder.finish()])
    // Resolves once the GPU has finished; measured even when frame callbacks are throttled.
    void device.queue
      .onSubmittedWorkDone()
      .then(() => {
        this.lastDrawMs = performance.now() - drawStarted
      })
      .catch(error => this.fail(error))
  }

  destroy(): void {
    this.disposed = true
    this.unsubscribeAA?.()
    this.unsubscribeAA = null
    if (this.frame) cancelAnimationFrame(this.frame)
    this.antiAliasingPass.destroy()
    this.vertexBuffer?.destroy()
    this.depth?.destroy()
    this.transparentVertices?.destroy()
    this.uniformBuffer?.destroy()
    try {
      this.context?.unconfigure()
    } catch {
      /* context may be lost */
    }
    this.device?.destroy()
    this.device = null
    this.context = null
    this.pipeline = null
    this.transparentPipeline = null
    this.makePipeline = null
    this.bindGroup = null
    this.transparentBindGroup = null
    this.uniformBuffer = null
    this.vertexBuffer = null
    this.transparentVertices = null
    this.depth = null
    this.depthView = null
    this.dragScratch = null
    this.packed = null
    this.transparentTree = null
    this.transparentData = null
    this.transparentDirection = null
    this.transparentTriangles = []
    this.ranges.clear()
    this.dragOffsets.clear()
    this.vertexCount = 0
    this.opaqueCount = 0
    this.frame = 0
  }
}
