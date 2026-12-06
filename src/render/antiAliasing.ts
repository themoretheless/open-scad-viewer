/**
 * Shared anti-aliasing mode setting and FXAA post-process pass for WebGPU
 * viewports (both the main WebGPURenderer and the Solid workspace SolidGpuLayer).
 */
import { storageGet, storageSet } from '../core/safeStorage'

export type AntiAliasingMode = 'off' | 'msaa2' | 'msaa4' | 'fxaa' | 'msaa4_fxaa'

export const ANTI_ALIASING_MODES: readonly AntiAliasingMode[] = ['off', 'msaa2', 'msaa4', 'fxaa', 'msaa4_fxaa']

export const DEFAULT_ANTI_ALIASING_MODE: AntiAliasingMode = 'msaa4'
export const ANTI_ALIASING_STORAGE_KEY = 'osv.antiAliasing'

export function antiAliasingModeLabel(mode: AntiAliasingMode, locale: 'ru' | 'en'): string {
  if (mode === 'off') return locale === 'ru' ? 'Выкл (1×)' : 'Off (1×)'
  if (mode === 'msaa2') return locale === 'ru' ? 'MSAA 2× (4× на WebGPU)' : 'MSAA 2× (4× on WebGPU)'
  if (mode === 'msaa4') return 'MSAA 4×'
  if (mode === 'fxaa') return 'FXAA'
  return locale === 'ru' ? 'MSAA 4× + FXAA' : 'MSAA 4× + FXAA'
}

export function isAntiAliasingMode(value: unknown): value is AntiAliasingMode {
  return typeof value === 'string' && (ANTI_ALIASING_MODES as readonly string[]).includes(value)
}

export function resolveAntiAliasingSpec(mode: AntiAliasingMode): { sampleCount: 1 | 4; fxaa: boolean } {
  // WebGPU standard guarantees sampleCount 1 and 4 across all conformant adapters;
  // msaa2 maps to 4x hardware MSAA on WebGPU so pipeline creation never fails validation.
  switch (mode) {
    case 'off':
      return { sampleCount: 1, fxaa: false }
    case 'msaa2':
      return { sampleCount: 4, fxaa: false }
    case 'fxaa':
      return { sampleCount: 1, fxaa: true }
    case 'msaa4_fxaa':
      return { sampleCount: 4, fxaa: true }
    case 'msaa4':
    default:
      return { sampleCount: 4, fxaa: false }
  }
}

type Listener = (mode: AntiAliasingMode) => void
const listeners = new Set<Listener>()
let currentMode: AntiAliasingMode | null = null

export function getAntiAliasingMode(): AntiAliasingMode {
  if (currentMode) return currentMode
  const raw = storageGet(ANTI_ALIASING_STORAGE_KEY)
  currentMode = isAntiAliasingMode(raw) ? raw : DEFAULT_ANTI_ALIASING_MODE
  return currentMode
}

export function setAntiAliasingModeSetting(mode: AntiAliasingMode): void {
  if (!isAntiAliasingMode(mode)) return
  if (getAntiAliasingMode() === mode) return
  currentMode = mode
  storageSet(ANTI_ALIASING_STORAGE_KEY, mode)
  for (const listener of listeners) listener(mode)
}

export function subscribeAntiAliasingMode(listener: Listener): () => void {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

export const FXAA_WGSL = /* wgsl */ `
@group(0) @binding(0) var src_tex: texture_2d<f32>;
@group(0) @binding(1) var src_samp: sampler;

struct FxaaOut {
  @builtin(position) position: vec4<f32>,
  @location(0) uv: vec2<f32>,
};

fn luma(rgb: vec3<f32>) -> f32 {
  return dot(sqrt(max(rgb, vec3<f32>(0.0))), vec3<f32>(0.299, 0.587, 0.114));
}

@vertex
fn vs(@builtin(vertex_index) vid: u32) -> FxaaOut {
  var corners = array<vec2<f32>, 6>(
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 1.0, -1.0),
    vec2<f32>( 1.0,  1.0),
    vec2<f32>(-1.0, -1.0),
    vec2<f32>( 1.0,  1.0),
    vec2<f32>(-1.0,  1.0),
  );
  let c = corners[vid];
  var out: FxaaOut;
  out.position = vec4<f32>(c, 0.0, 1.0);
  out.uv = vec2<f32>((c.x + 1.0) * 0.5, (1.0 - c.y) * 0.5);
  return out;
}

@fragment
fn fs(in: FxaaOut) -> @location(0) vec4<f32> {
  let dims = vec2<f32>(textureDimensions(src_tex));
  let rcp = vec2<f32>(1.0) / max(dims, vec2<f32>(1.0));
  let uv = in.position.xy * rcp;
  let rgbaM = textureSampleLevel(src_tex, src_samp, uv, 0.0);
  let rgbM = rgbaM.rgb;
  let lumaM = luma(rgbM);
  let lumaNW = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>(-1.0, -1.0) * rcp, 0.0).rgb);
  let lumaNE = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>( 1.0, -1.0) * rcp, 0.0).rgb);
  let lumaSW = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>(-1.0,  1.0) * rcp, 0.0).rgb);
  let lumaSE = luma(textureSampleLevel(src_tex, src_samp, uv + vec2<f32>( 1.0,  1.0) * rcp, 0.0).rgb);

  let lumaMin = min(lumaM, min(min(lumaNW, lumaNE), min(lumaSW, lumaSE)));
  let lumaMax = max(lumaM, max(max(lumaNW, lumaNE), max(lumaSW, lumaSE)));
  let range = lumaMax - lumaMin;
  if (range < max(0.0312, lumaMax * 0.125)) {
    return rgbaM;
  }

  var dir = vec2<f32>(
    -((lumaNW + lumaNE) - (lumaSW + lumaSE)),
    ((lumaNW + lumaSW) - (lumaNE + lumaSE)),
  );
  let dirReduce = max((lumaNW + lumaNE + lumaSW + lumaSE) * (0.25 * (1.0 / 8.0)), 1.0 / 128.0);
  let rcpDirMin = 1.0 / (min(abs(dir.x), abs(dir.y)) + dirReduce);
  dir = clamp(dir * rcpDirMin, vec2<f32>(-8.0), vec2<f32>(8.0)) * rcp;

  let rgbA = 0.5 * (
    textureSampleLevel(src_tex, src_samp, uv + dir * (1.0 / 3.0 - 0.5), 0.0).rgb +
    textureSampleLevel(src_tex, src_samp, uv + dir * (2.0 / 3.0 - 0.5), 0.0).rgb
  );
  let rgbB = rgbA * 0.5 + 0.25 * (
    textureSampleLevel(src_tex, src_samp, uv + dir * -0.5, 0.0).rgb +
    textureSampleLevel(src_tex, src_samp, uv + dir *  0.5, 0.0).rgb
  );
  let lumaB = luma(rgbB);
  let out_rgb = select(rgbB, rgbA, lumaB < lumaMin || lumaB > lumaMax);
  return vec4<f32>(out_rgb, rgbaM.a);
}
`

const USAGE_RENDER_ATTACHMENT = 0x10
const USAGE_TEXTURE_BINDING = 0x04
const STAGE_FRAGMENT = 0x02

export interface PreparedAaPass {
  readonly sampleCount: 1 | 4
  readonly fxaa: boolean
  readonly colorView: GPUTextureView
  readonly resolveTarget: GPUTextureView | undefined
  readonly singleSampleView: GPUTextureView
}

/**
 * Manages optional MSAA color resolve and FXAA post-processing attachments for
 * a WebGPU viewport without inflating the main renderer class.
 */
export class GpuAntiAliasingPass {
  private msaaTex: GPUTexture | null = null
  private msaaView: GPUTextureView | null = null
  private msaaW = 0
  private msaaH = 0
  private msaaCount = 0
  private msaaFmt: GPUTextureFormat | null = null

  private fxaaTex: GPUTexture | null = null
  private fxaaView: GPUTextureView | null = null
  private fxaaBG: GPUBindGroup | null = null
  private fxaaW = 0
  private fxaaH = 0
  private fxaaFmt: GPUTextureFormat | null = null

  private bgl: GPUBindGroupLayout | null = null
  private sampler: GPUSampler | null = null
  private pipeline: GPURenderPipeline | null = null
  private pipelineFmt: GPUTextureFormat | null = null

  prepare(
    device: GPUDevice,
    format: GPUTextureFormat,
    width: number,
    height: number,
    mode: AntiAliasingMode,
    swapchainView: GPUTextureView,
  ): PreparedAaPass {
    const w = Math.max(1, Math.round(width))
    const h = Math.max(1, Math.round(height))
    const { sampleCount, fxaa } = resolveAntiAliasingSpec(mode)

    if (sampleCount > 1) {
      if (
        !this.msaaTex ||
        !this.msaaView ||
        this.msaaW !== w ||
        this.msaaH !== h ||
        this.msaaCount !== sampleCount ||
        this.msaaFmt !== format
      ) {
        this.msaaTex?.destroy()
        this.msaaTex = device.createTexture({
          size: [w, h],
          sampleCount,
          format,
          usage: USAGE_RENDER_ATTACHMENT,
        })
        this.msaaView = this.msaaTex.createView()
        this.msaaW = w
        this.msaaH = h
        this.msaaCount = sampleCount
        this.msaaFmt = format
      }
    } else if (this.msaaTex) {
      this.msaaTex.destroy()
      this.msaaTex = null
      this.msaaView = null
      this.msaaCount = 0
    }

    if (fxaa) {
      this.ensurePipeline(device, format)
      if (
        !this.fxaaTex ||
        !this.fxaaView ||
        !this.fxaaBG ||
        this.fxaaW !== w ||
        this.fxaaH !== h ||
        this.fxaaFmt !== format
      ) {
        this.fxaaTex?.destroy()
        this.fxaaTex = device.createTexture({
          size: [w, h],
          format,
          usage: USAGE_RENDER_ATTACHMENT | USAGE_TEXTURE_BINDING,
        })
        this.fxaaView = this.fxaaTex.createView()
        this.fxaaBG = device.createBindGroup({
          layout: this.bgl!,
          entries: [
            { binding: 0, resource: this.fxaaView },
            { binding: 1, resource: this.sampler! },
          ],
        })
        this.fxaaW = w
        this.fxaaH = h
        this.fxaaFmt = format
      }
    } else if (this.fxaaTex) {
      this.fxaaTex.destroy()
      this.fxaaTex = null
      this.fxaaView = null
      this.fxaaBG = null
    }

    const singleSampleView = fxaa ? this.fxaaView! : swapchainView
    return {
      sampleCount,
      fxaa,
      colorView: sampleCount > 1 ? this.msaaView! : singleSampleView,
      resolveTarget: sampleCount > 1 ? singleSampleView : undefined,
      singleSampleView,
    }
  }

  encodeFxaa(encoder: GPUCommandEncoder, swapchainView: GPUTextureView): void {
    if (!this.pipeline || !this.fxaaBG) return
    const pass = encoder.beginRenderPass({
      colorAttachments: [
        {
          view: swapchainView,
          clearValue: { r: 0, g: 0, b: 0, a: 0 },
          loadOp: 'clear',
          storeOp: 'store',
        },
      ],
    })
    pass.setPipeline(this.pipeline)
    pass.setBindGroup(0, this.fxaaBG)
    pass.draw(6)
    pass.end()
  }

  private ensurePipeline(device: GPUDevice, format: GPUTextureFormat): void {
    if (this.pipeline && this.pipelineFmt === format) return
    if (!this.bgl) {
      this.bgl = device.createBindGroupLayout({
        entries: [
          { binding: 0, visibility: STAGE_FRAGMENT, texture: { sampleType: 'float' } },
          { binding: 1, visibility: STAGE_FRAGMENT, sampler: { type: 'filtering' } },
        ],
      })
    }
    if (!this.sampler) {
      this.sampler = device.createSampler({ magFilter: 'linear', minFilter: 'linear' })
    }
    const module = device.createShaderModule({ code: FXAA_WGSL })
    const layout = device.createPipelineLayout({ bindGroupLayouts: [this.bgl] })
    this.pipeline = device.createRenderPipeline({
      layout,
      vertex: { module, entryPoint: 'vs' },
      fragment: { module, entryPoint: 'fs', targets: [{ format }] },
      primitive: { topology: 'triangle-list' },
    })
    this.pipelineFmt = format
  }

  releaseTargets(): void {
    this.msaaTex?.destroy()
    this.msaaTex = null
    this.msaaView = null
    this.msaaCount = 0
    this.fxaaTex?.destroy()
    this.fxaaTex = null
    this.fxaaView = null
    this.fxaaBG = null
  }

  destroy(): void {
    this.releaseTargets()
    this.bgl = null
    this.sampler = null
    this.pipeline = null
    this.pipelineFmt = null
  }
}
