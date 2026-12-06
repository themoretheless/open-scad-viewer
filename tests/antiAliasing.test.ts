import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  ANTI_ALIASING_MODES,
  DEFAULT_ANTI_ALIASING_MODE,
  antiAliasingModeLabel,
  getAntiAliasingMode,
  GpuAntiAliasingPass,
  isAntiAliasingMode,
  resolveAntiAliasingSpec,
  setAntiAliasingModeSetting,
  subscribeAntiAliasingMode,
} from '../src/render/antiAliasing'

afterEach(() => {
  setAntiAliasingModeSetting(DEFAULT_ANTI_ALIASING_MODE)
  vi.unstubAllGlobals()
})

describe('anti-aliasing modes and GPU pass', () => {
  it('validates all 5 modes and resolves hardware MSAA + FXAA flags', () => {
    expect(ANTI_ALIASING_MODES).toEqual(['off', 'msaa2', 'msaa4', 'fxaa', 'msaa4_fxaa'])
    expect(isAntiAliasingMode('msaa4')).toBe(true)
    expect(isAntiAliasingMode('unknown')).toBe(false)

    expect(resolveAntiAliasingSpec('off')).toEqual({ sampleCount: 1, fxaa: false })
    expect(resolveAntiAliasingSpec('msaa2')).toEqual({ sampleCount: 4, fxaa: false })
    expect(resolveAntiAliasingSpec('msaa4')).toEqual({ sampleCount: 4, fxaa: false })
    expect(resolveAntiAliasingSpec('fxaa')).toEqual({ sampleCount: 1, fxaa: true })
    expect(resolveAntiAliasingSpec('msaa4_fxaa')).toEqual({ sampleCount: 4, fxaa: true })
  })

  it('labels the WebGPU 2x compatibility mode without overstating hardware sample count', () => {
    expect(antiAliasingModeLabel('msaa2', 'en')).toBe('MSAA 2× (4× on WebGPU)')
    expect(antiAliasingModeLabel('msaa2', 'ru')).toBe('MSAA 2× (4× на WebGPU)')
  })

  it('notifies subscribers when the anti-aliasing setting changes', () => {
    const seen: string[] = []
    const stop = subscribeAntiAliasingMode(mode => seen.push(mode))
    setAntiAliasingModeSetting('fxaa')
    setAntiAliasingModeSetting('msaa4_fxaa')
    expect(getAntiAliasingMode()).toBe('msaa4_fxaa')
    expect(seen).toEqual(['fxaa', 'msaa4_fxaa'])
    stop()
  })

  it('allocates MSAA resolve and FXAA color attachments per mode and encodes FXAA', () => {
    const textures: Array<Record<string, unknown>> = []
    const passes: Array<Record<string, unknown>> = []
    const device = {
      createTexture: vi.fn((desc: Record<string, unknown>) => {
        const tex = { desc, createView: () => ({ tex: desc }), destroy: vi.fn() }
        textures.push(tex)
        return tex
      }),
      createBindGroupLayout: vi.fn(() => ({})),
      createPipelineLayout: vi.fn(() => ({})),
      createSampler: vi.fn(() => ({})),
      createShaderModule: vi.fn(() => ({})),
      createRenderPipeline: vi.fn(() => ({})),
      createBindGroup: vi.fn(() => ({})),
    } as unknown as GPUDevice

    const encoder = {
      beginRenderPass: vi.fn((desc: Record<string, unknown>) => {
        passes.push(desc)
        return {
          setPipeline: vi.fn(),
          setBindGroup: vi.fn(),
          draw: vi.fn(),
          end: vi.fn(),
        }
      }),
    } as unknown as GPUCommandEncoder

    const swapchainView = { swapchain: true } as unknown as GPUTextureView
    const aa = new GpuAntiAliasingPass()

    const msaa4 = aa.prepare(device, 'bgra8unorm', 800, 600, 'msaa4', swapchainView)
    expect(msaa4.sampleCount).toBe(4)
    expect(msaa4.fxaa).toBe(false)
    expect(msaa4.resolveTarget).toBe(swapchainView)
    expect(msaa4.colorView).not.toBe(swapchainView)

    const combo = aa.prepare(device, 'bgra8unorm', 800, 600, 'msaa4_fxaa', swapchainView)
    expect(combo.sampleCount).toBe(4)
    expect(combo.fxaa).toBe(true)
    expect(combo.resolveTarget).toBe(combo.singleSampleView)
    expect(combo.resolveTarget).not.toBe(swapchainView)

    aa.encodeFxaa(encoder, swapchainView)
    expect(passes).toHaveLength(1)
    aa.destroy()
  })
})
