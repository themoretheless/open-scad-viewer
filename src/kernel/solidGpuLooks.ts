import { getEnvPreset } from '../render/rendererContracts'
import { ENV_MAP_FORMAT } from '../render/textureResources'
import { SOLID_PATTERNS, SOLID_TEXTURE_LAYERS, SOLID_TEXTURE_PIXELS, type SolidTexture } from './solidTexture'

export interface SolidLook {
  id: string
  texture?: SolidTexture | undefined
  /** Lowest corner of the body: the pattern starts here and so moves with it. */
  anchor: readonly [number, number, number]
}
/** Floats of one look: corner and pattern number, then cosine, sine, repeats per mm and picture layer. */
const LOOK_FLOATS = 8

/** Textures and per-body looks behind one bind group of the Solid display. */
export class SolidGpuLooks {
  private readonly sampler: GPUSampler
  private readonly blankEnvironment: GPUTexture
  private images: GPUTexture
  private environment: GPUTexture
  private looks: GPUBuffer | null = null
  private data = new Float32Array(LOOK_FLOATS)
  private order: SolidLook[] = []
  private layers = new Map<string, number>()
  private environmentToken = 0
  private environmentId = 'none'
  private imageToken = 0
  private destroyed = false

  constructor(
    private readonly device: GPUDevice,
    private readonly onChange: () => void,
    private readonly onError: (error: unknown) => void,
  ) {
    this.sampler = device.createSampler({
      magFilter: 'linear',
      minFilter: 'linear',
      addressModeU: 'repeat',
      addressModeV: 'repeat',
    })
    this.blankEnvironment = this.texture([1, 1], ENV_MAP_FORMAT)
    this.environment = this.blankEnvironment
    this.images = this.texture([1, 1, 1], ENV_MAP_FORMAT)
    this.setBodies([])
  }

  private texture(size: number[], format: GPUTextureFormat): GPUTexture {
    return this.device.createTexture({
      size,
      format,
      usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST | GPUTextureUsage.RENDER_ATTACHMENT,
    })
  }

  /** Entries 1 to 4 of the bind group. */
  entries(): GPUBindGroupEntry[] {
    return [
      { binding: 1, resource: { buffer: this.looks! } },
      { binding: 2, resource: this.environment.createView() },
      { binding: 3, resource: this.sampler },
      { binding: 4, resource: this.images.createView({ dimension: '2d-array' }) },
    ]
  }

  get lit(): boolean {
    return this.environment !== this.blankEnvironment
  }

  setBodies(bodies: readonly SolidLook[]): void {
    this.order = [...bodies]
    this.data = new Float32Array(Math.max(1, bodies.length) * LOOK_FLOATS)
    this.loadImages(bodies)
    for (const [index, { texture, anchor }] of bodies.entries()) {
      const angle = ((texture?.angleDeg ?? 0) * Math.PI) / 180
      const layer = texture?.image === undefined ? 0 : (this.layers.get(texture.image) ?? -1)
      const pattern = texture && layer >= 0 ? SOLID_PATTERNS.indexOf(texture.pattern) + 1 : 0
      this.data.set(
        [...anchor, pattern, Math.cos(angle), Math.sin(angle), 1 / (texture?.sizeMm ?? 1), layer],
        index * LOOK_FLOATS,
      )
    }
    this.looks?.destroy()
    this.looks = this.device.createBuffer({
      size: this.data.byteLength,
      usage: GPUBufferUsage.STORAGE | GPUBufferUsage.COPY_DST,
    })
    this.device.queue.writeBuffer(this.looks, 0, this.data)
    this.onChange()
  }

  /** The pattern of a dragged body goes with it. */
  setDragOffset(ids: readonly string[], delta: readonly [number, number, number]): void {
    const moved = this.data.slice()
    let any = false
    for (const [index, { id }] of this.order.entries()) {
      if (!ids.includes(id)) continue
      any = true
      for (let k = 0; k < 3; k++) moved[index * LOOK_FLOATS + k]! += delta[k]!
    }
    if (any && this.looks) this.device.queue.writeBuffer(this.looks, 0, moved)
  }

  private loadImages(bodies: readonly SolidLook[]): void {
    const wanted = [...new Set(bodies.flatMap(body => body.texture?.image ?? []))].slice(0, SOLID_TEXTURE_LAYERS)
    if (wanted.length === this.layers.size && wanted.every(image => this.layers.has(image))) return
    const token = ++this.imageToken
    this.layers = new Map(wanted.map((image, layer) => [image, layer]))
    this.images.destroy()
    this.images = this.texture(
      wanted.length ? [SOLID_TEXTURE_PIXELS, SOLID_TEXTURE_PIXELS, wanted.length] : [1, 1, 1],
      ENV_MAP_FORMAT,
    )
    const target = this.images
    for (const [layer, image] of wanted.entries())
      fetch(image)
        .then(response => response.blob())
        .then(blob =>
          createImageBitmap(blob, { resizeWidth: SOLID_TEXTURE_PIXELS, resizeHeight: SOLID_TEXTURE_PIXELS }),
        )
        .then(bitmap => {
          if (!this.destroyed && token === this.imageToken) {
            this.device.queue.copyExternalImageToTexture(
              { source: bitmap },
              { texture: target, origin: [0, 0, layer] },
              [SOLID_TEXTURE_PIXELS, SOLID_TEXTURE_PIXELS],
            )
            this.onChange()
          }
          bitmap.close()
        })
        .catch(this.onError)
  }

  async setEnvironment(id: string): Promise<void> {
    if (id === this.environmentId) return
    this.environmentId = id
    const token = ++this.environmentToken
    const bind = (texture: GPUTexture) => {
      if (this.lit) this.environment.destroy()
      this.environment = texture
      this.onChange()
    }
    const url = getEnvPreset(id)?.url
    if (!url) {
      bind(this.blankEnvironment)
      return
    }
    try {
      const response = await fetch(url)
      if (!response.ok) throw Error(`Environment picture failed to load (${response.status}).`)
      const bitmap = await createImageBitmap(await response.blob())
      if (!this.destroyed && token === this.environmentToken) {
        const texture = this.texture([bitmap.width, bitmap.height], ENV_MAP_FORMAT)
        this.device.queue.copyExternalImageToTexture({ source: bitmap }, { texture }, [bitmap.width, bitmap.height])
        bind(texture)
      }
      bitmap.close()
    } catch (error) {
      if (token === this.environmentToken) this.onError(error)
    }
  }

  destroy(): void {
    this.destroyed = true
    this.looks?.destroy()
    this.images.destroy()
    if (this.lit) this.environment.destroy()
    this.blankEnvironment.destroy()
  }
}
