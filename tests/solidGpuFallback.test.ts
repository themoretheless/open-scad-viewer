import { afterEach, expect, it, vi } from 'vitest'
import { SolidGpuLayer } from '../src/kernel/solidGpuView'
afterEach(() => vi.unstubAllGlobals())
function fixture() {
  let lose!: () => void, frame!: FrameRequestCallback
  const lost = new Promise<void>(resolve => {
    lose = resolve
  })
  const pass = {
    end: vi.fn(),
    setPipeline: vi.fn(),
    setBindGroup: vi.fn(),
    setVertexBuffer: vi.fn(),
    draw: vi.fn(),
    setIndexBuffer: vi.fn(),
    drawIndexed: vi.fn(),
  }
  const device = {
    lost,
    destroy: vi.fn(() => lose()),
    addEventListener: vi.fn(),
    createShaderModule: () => ({}),
    createRenderPipeline: () => ({ getBindGroupLayout: () => ({}) }),
    createBuffer: () => ({ destroy: vi.fn() }),
    createBindGroup: vi.fn(() => ({})),
    createSampler: () => ({}),
    createTexture: () => ({ createView: () => ({}), destroy: vi.fn() }),
    createCommandEncoder: () => ({ beginRenderPass: () => pass, finish: () => ({}) }),
    queue: {
      copyExternalImageToTexture: vi.fn(),
      writeBuffer: vi.fn(),
      submit: vi.fn(),
      onSubmittedWorkDone: () => Promise.resolve(),
    },
  }
  const context = { configure: vi.fn(), unconfigure: vi.fn(), getCurrentTexture: () => ({ createView: () => ({}) }) }
  vi.stubGlobal('navigator', {
    gpu: {
      requestAdapter: async () => ({ requestDevice: async () => device }),
      getPreferredCanvasFormat: () => 'bgra8unorm',
    },
  })
  vi.stubGlobal('GPUBufferUsage', { UNIFORM: 1, COPY_DST: 2, VERTEX: 4, INDEX: 8, STORAGE: 16 })
  vi.stubGlobal('GPUTextureUsage', { RENDER_ATTACHMENT: 1, TEXTURE_BINDING: 2, COPY_DST: 4 })
  vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
    frame = callback
    return 1
  })
  vi.stubGlobal('cancelAnimationFrame', vi.fn())
  const diagnostic = vi.fn(),
    unavailable = vi.fn(),
    layer = new SolidGpuLayer(
      { width: 100, height: 100, getContext: () => context, setAttribute: diagnostic } as unknown as HTMLCanvasElement,
      unavailable,
    )
  return { layer, pass, device, context, lose, unavailable, diagnostic, draw: () => frame(0) }
}
it('notifies the view exactly once after device loss', async () => {
  const f = fixture()
  expect(await f.layer.init()).toBe(true)
  f.lose()
  await Promise.resolve()
  await Promise.resolve()
  expect(f.layer.ready).toBe(false)
  expect(f.unavailable).toHaveBeenCalledTimes(1)
  f.layer.destroy()
  expect(f.unavailable).toHaveBeenCalledTimes(1)
})
it('switches to fallback when queue completion rejects', async () => {
  const f = fixture()
  await f.layer.init()
  f.device.queue.onSubmittedWorkDone = () => Promise.reject(new Error('device unavailable'))
  f.layer.setBodies([])
  f.draw()
  await Promise.resolve()
  await Promise.resolve()
  await Promise.resolve()
  expect(f.unavailable).toHaveBeenCalledTimes(1)
  expect(f.layer.ready).toBe(false)
})
it('does not notify an unmounted view after normal disposal', async () => {
  const f = fixture()
  await f.layer.init()
  f.layer.destroy()
  await Promise.resolve()
  await Promise.resolve()
  expect(f.unavailable).not.toHaveBeenCalled()
})

it('preserves the renderer failure reason before releasing resources', async () => {
  const f = fixture()
  await f.layer.init()
  f.layer.setBodies([
    {
      id: 'invalid',
      positions: new Float32Array([0, 0, 0, 1, 0, 0, 0, 1, 0]),
      normals: new Float32Array(9),
      hues: new Float32Array(1),
      opacity: NaN,
    },
  ])
  expect(f.diagnostic).toHaveBeenCalledWith('data-gpu-error', 'Invalid material opacity')
  expect(f.unavailable).toHaveBeenCalledTimes(1)
  expect(f.layer.ready).toBe(false)
})

it('releases the acquired device and context if pipeline initialization throws', async () => {
  const f = fixture()
  f.device.createRenderPipeline = () => {
    throw Error('pipeline unavailable')
  }
  expect(await f.layer.init()).toBe(false)
  expect(f.device.destroy).toHaveBeenCalledTimes(1)
  expect(f.context.unconfigure).toHaveBeenCalledTimes(1)
  expect(f.layer.ready).toBe(false)
  expect(f.unavailable).not.toHaveBeenCalled()
})

const triangle = (id: string, z: number, more: object = {}) => ({
  id,
  positions: new Float32Array([5, 6, z, 9, 6, z, 5, 9, z]),
  normals: new Float32Array([0, 0, 1, 0, 0, 1, 0, 0, 1]),
  hues: new Float32Array([-1]),
  ...more,
})
/** Data of the last write into a buffer of the given length. */
const written = (f: ReturnType<typeof fixture>, length: number) =>
  f.device.queue.writeBuffer.mock.calls.map(call => call[2]).findLast(data => data.length === length)

it('sends the pattern of a body with its corner and moves it along with the drag', async () => {
  const f = fixture()
  await f.layer.init()
  f.layer.setBodies([
    triangle('plain', 1),
    triangle('oak', 2, { texture: { pattern: 'wood', sizeMm: 4, angleDeg: 90 } }),
  ])
  expect([...written(f, 16)].map(x => Math.round(x * 1e6) / 1e6)).toEqual([
    0, 0, 0, 0, 1, 0, 1, 0, 5, 6, 2, 1, 0, 1, 0.25, 0,
  ])
  expect(written(f, 6 * 14)[3 * 14 + 13]).toBe(1)
  f.layer.setDragOffset(['oak'], [1, 2, 3])
  expect([...written(f, 16)].slice(8, 11)).toEqual([6, 8, 5])
})

it('uploads transparent corners once and only their order after a turn', async () => {
  const f = fixture()
  await f.layer.init()
  f.layer.setBodies([triangle('a', 0, { opacity: 0.5 }), triangle('b', 1, { opacity: 0.5 })])
  f.draw()
  const corners = () => f.device.queue.writeBuffer.mock.calls.filter(call => call[2].length === 6 * 14).length
  const before = corners()
  const order = () => [...written(f, 6)]
  const first = order()
  f.layer.setView({ camera: { yaw: 0, pitch: -Math.PI / 2 }, viewBox: [0, 0, 10] })
  f.draw()
  expect(corners()).toBe(before)
  expect([...order()].sort()).toEqual([0, 1, 2, 3, 4, 5])
  expect(f.pass.drawIndexed).toHaveBeenLastCalledWith(6)
  f.layer.setView({ camera: { yaw: 0, pitch: Math.PI / 2 }, viewBox: [0, 0, 10] })
  f.draw()
  expect(order()).not.toEqual(first[0] === order()[0] ? first.toReversed() : first)
})

it('lights the scene with a chosen picture and keeps working when it does not load', async () => {
  const f = fixture()
  vi.stubGlobal('fetch', async () => ({ ok: true, blob: async () => ({}) }))
  vi.stubGlobal('createImageBitmap', async () => ({ width: 4, height: 2, close: () => {} }))
  await f.layer.init()
  f.layer.setBodies([triangle('a', 0)])
  f.draw()
  expect(written(f, 20)[19]).toBe(0)
  f.layer.setEnvironment('outdoor-sky')
  await vi.waitFor(() => expect(f.device.queue.copyExternalImageToTexture).toHaveBeenCalledTimes(1))
  f.draw()
  expect(written(f, 20)[19]).toBe(1)
  vi.stubGlobal('fetch', async () => ({ ok: false, status: 404 }))
  f.layer.setEnvironment('workshop')
  await vi.waitFor(() =>
    expect(f.diagnostic).toHaveBeenCalledWith('data-texture-error', expect.stringContaining('404')),
  )
  expect(f.layer.ready).toBe(true)
  f.layer.setEnvironment('none')
  f.draw()
  expect(written(f, 20)[19]).toBe(0)
})
