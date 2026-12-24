// Draws one deep scene on a real GPU without levels and at each display quality:
// frame time, live buffer bytes and pictures of the coarse levels and boxes.
import assert from 'node:assert/strict'
import { mkdir, writeFile } from 'node:fs/promises'
import { createServer } from 'vite'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'

const output = process.argv[2] ?? '/tmp/display-levels-check'
await mkdir(output, { recursive: true })
const server = await createServer({
  root: process.cwd(),
  logLevel: 'error',
  server: { host: '127.0.0.1', port: 0 },
  optimizeDeps: { noDiscovery: true },
  plugins: [
    {
      name: 'display-levels-page',
      configureServer(s) {
        s.middlewares.use((req, res, next) => {
          if (req.url !== '/display-levels-check') return next()
          res.setHeader('Content-Type', 'text/html')
          res.end(
            '<!doctype html><link rel="icon" href="data:,"><body style="margin:0"><canvas style="width:1200px;height:800px;display:block"></canvas>',
          )
        })
      },
    },
  ],
})
await server.listen()
let browser
try {
  const { playwright } = await loadQualificationPlaywrightPackage()
  browser = await playwright.chromium.launch({
    executablePath: process.env.CHROMIUM_EXECUTABLE || undefined,
    headless: process.env.SOLID_GPU_HEADED !== '1',
    args: ['--enable-unsafe-webgpu'],
  })
  const page = await browser.newPage({ viewport: { width: 1200, height: 800 } })
  const errors = []
  page.on('pageerror', error => errors.push(String(error)))
  page.on('console', message => message.type() === 'error' && errors.push(message.text()))
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/display-levels-check`)
  const adapter = await page.evaluate(async () => {
    const gpu = (window.gpu = { bytes: 0, errors: [], queue: null, adapter: '' })
    const request = navigator.gpu.requestAdapter.bind(navigator.gpu)
    navigator.gpu.requestAdapter = async (...args) => {
      const found = await request(...args)
      if (!found) return found
      gpu.adapter = `${found.info?.vendor ?? ''} ${found.info?.architecture ?? ''}`.trim()
      const open = found.requestDevice.bind(found)
      found.requestDevice = async (...options) => {
        const device = await open(...options)
        device.addEventListener('uncapturederror', event => gpu.errors.push(event.error.message))
        const create = device.createBuffer.bind(device)
        device.createBuffer = descriptor => {
          const buffer = create(descriptor)
          const destroy = buffer.destroy.bind(buffer)
          let alive = true
          gpu.bytes += descriptor.size
          buffer.destroy = () => {
            if (alive) gpu.bytes -= descriptor.size
            alive = false
            destroy()
          }
          return buffer
        }
        gpu.queue = device.queue
        return device
      }
      return found
    }
    await (await import('/src/kernel/geometry/kernel.ts')).warmGeometryKernel()
    const { WebGPURenderer } = await import('/src/render/webgpuRenderer.ts')
    const { buildMeshBvh } = await import('/src/kernel/meshBvh.ts')
    const { DISPLAY_BUDGET_PRESETS } = await import('/src/render/displayScheduler.ts')
    const sphere = n => {
      const points = []
      for (let i = 0; i <= n; i++)
        for (let j = 0; j <= n; j++) {
          const a = (Math.PI * i) / n
          const b = (2 * Math.PI * j) / n
          const p = [Math.sin(a) * Math.cos(b), Math.sin(a) * Math.sin(b), Math.cos(a)]
          points.push(...p, ...p)
        }
      const at = (i, j) => i * (n + 1) + j
      const order = []
      for (let i = 0; i < n; i++)
        for (let j = 0; j < n; j++) {
          if (i) order.push(at(i, j), at(i + 1, j), at(i, j + 1))
          if (i < n - 1) order.push(at(i, j + 1), at(i + 1, j), at(i + 1, j + 1))
        }
      const vertices = new Float32Array(points)
      const indices = new Uint32Array(order)
      return {
        vertices,
        indices,
        edgeIndices: new Uint32Array(0),
        faceIds: new Uint32Array(indices.length / 3),
        provenance: [],
        bvh: buildMeshBvh(vertices, indices),
        triangleCount: indices.length / 3,
        errorUpper: 5 / (n * n),
      }
    }
    const lods = [sphere(12), sphere(48), sphere(150)]
    // Rows of balls that go away from the eye, so one frame holds every distance.
    const scene = withLevels =>
      Array.from({ length: 400 }, (_, index) => ({
        ...lods[2],
        ...(withLevels ? { lods } : {}),
        entityId: `ball:${index}`,
        geometryAssetId: 'asset:ball',
        color: [0.85, 0.5, 0.25, 1],
        transform: new Float32Array([
          1,
          0,
          0,
          ((index % 8) - 3.5) * 3,
          0,
          1,
          0,
          Math.floor(index / 8) * 8,
          0,
          0,
          1,
          0,
          0,
          0,
          0,
          1,
        ]),
      }))
    const renderer = new WebGPURenderer()
    if (!(await renderer.init(document.querySelector('canvas')))) throw Error('WebGPU initialization failed')
    const pass = GPURenderPassEncoder.prototype
    const draw = pass.drawIndexed
    pass.drawIndexed = function (count, instances = 1, ...rest) {
      gpu.calls++
      gpu.indices += count * instances
      return draw.call(this, count, instances, ...rest)
    }
    // Choosing the levels and encoding the frame are the two main thread halves.
    const timed = (method, before = () => {}) => {
      const run = renderer[method]
      renderer[method] = function () {
        before()
        const start = performance.now()
        const result = run.call(this)
        gpu[method] = performance.now() - start
        return result
      }
    }
    timed('applyMeshLods')
    timed('render', () => (gpu.calls = gpu.indices = 0))
    window.levels = {
      async measure(quality) {
        renderer.setDisplayBudget(DISPLAY_BUDGET_PRESETS[quality === 'none' ? 'medium' : quality])
        renderer.setMeshes(scene(quality !== 'none'))
        const view = yaw => {
          const state = renderer.getCameraState()
          renderer.restoreCameraState({
            ...state,
            yaw,
            pitch: 0.25,
            distance: 30,
            target: [0, 0, 0],
            projection: 'perspective',
          })
        }
        const frame = () => new Promise(resolve => requestAnimationFrame(resolve))
        for (let i = 0; i < 30; i++) {
          view(0.001 * (i % 2))
          await frame()
        }
        await new Promise(resolve => setTimeout(resolve, 500))
        await gpu.queue.onSubmittedWorkDone()
        const times = []
        for (let i = 0; i < 60; i++) {
          view(0.001 * (i + 1))
          const start = performance.now()
          await frame()
          await frame()
          await gpu.queue.onSubmittedWorkDone()
          times.push(performance.now() - start)
        }
        times.sort((a, b) => a - b)
        // Main thread share of a frame, and what the frame draws.
        const cpu = []
        for (let i = 0; i < 60; i++) {
          view(0.001 * (i + 1))
          await frame()
          cpu.push([gpu.applyMeshLods, gpu.render])
        }
        const middle = part => cpu.map(sample => sample[part]).sort((a, b) => a - b)[30]
        await gpu.queue.onSubmittedWorkDone()
        return {
          medianMs: times[30],
          p95Ms: times[56],
          chooseMs: middle(0),
          encodeMs: middle(1),
          drawCalls: gpu.calls,
          triangles: gpu.indices / 3,
          bufferBytes: gpu.bytes,
        }
      },
      destroy() {
        renderer.destroy()
        return gpu.bytes
      },
    }
    return gpu.adapter
  })
  const results = {}
  for (const quality of ['none', 'low', 'medium', 'high']) {
    results[quality] = await page.evaluate(name => window.levels.measure(name), quality)
    await page.screenshot({ path: `${output}/${quality}.png` })
  }
  const drawn = ['low', 'medium', 'high', 'none'].map(quality => results[quality].triangles)
  assert.deepEqual(
    drawn,
    [...drawn].sort((a, b) => a - b),
    'better quality draws more triangles',
  )
  assert.ok(drawn[2] < drawn[3] / 10, 'levels draw a small part of the published triangles')
  const leftBytes = await page.evaluate(() => window.levels.destroy())
  assert.deepEqual(await page.evaluate(() => window.gpu.errors), [])
  assert.deepEqual(errors, [])
  const report = { browser: browser.version(), adapter, results, leftBytes }
  await writeFile(`${output}/report.json`, JSON.stringify(report, null, 2) + '\n')
  console.log(JSON.stringify(report, null, 2))
} finally {
  await browser?.close()
  await server.close()
}
