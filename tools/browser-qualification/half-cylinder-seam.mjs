// Input directory contains the crossing_ss_bridge_input requests and their
// inspect-request replies, named <fixture>-<operation>[-native].json.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { join } from 'node:path'
import { chromium } from 'playwright'
import { createServer } from 'vite'

const directory = process.argv[2]
const read = async name => JSON.parse(await readFile(join(directory, name), 'utf8'))
const server = await createServer({configFile: false, optimizeDeps: {noDiscovery: true}, logLevel: 'error', server: {host: '127.0.0.1', port: 0}})
let browser
try {
  await server.listen()
  browser = await chromium.launch(process.env.CHROMIUM_EXECUTABLE ? {executablePath: process.env.CHROMIUM_EXECUTABLE} : {})
  for (const delivery of ['network', 'embedded']) {
    const page = await browser.newPage()
    await page.route('**/__half-cylinder', route => route.fulfill({contentType: 'text/html', body: '<title>Cylinder seam</title>'}))
    await page.goto(new URL('/__half-cylinder', server.resolvedUrls.local[0]).href)
    await page.evaluate(async delivery => {
      if (delivery === 'network') {
        const {setOptionalWasmCompiler} = await import('/src/kernel/wasmCompilation.ts')
        const {compileStreamingWasm} = await import('/src/kernel/wasmStreaming.ts')
        setOptionalWasmCompiler(async (...args) => {
          const module = await compileStreamingWasm(...args)
          if (!module) throw new Error('Network compilation failed')
          return module
        })
      }
      const kernel = await import('/src/kernel/geometry/kernel.ts')
      await kernel.warmGeometryKernel()
    }, delivery)
    const unequal = process.argv[3] === 'steinmetz-unequal-cap'
    const fixtures = unequal ? ['steinmetz-unequal-cap'] : ['half-cylinder', 'half-cylinder-shifted', 'capped-half-cylinder', 'capped-half-cylinder-shifted']
    for (const fixture of fixtures) {
      for (const operation of (unequal || fixture.startsWith('capped-') ? ['intersection'] : ['intersection', 'difference'])) {
        const stem = fixture + '-' + operation
        const request = await read(stem + '.json')
        const expected = await read(stem + '-native.json')
        assert.equal(expected.ok, true)
        assert.equal(request.operation, operation)
        const result = await page.evaluate(async ({op, ...args}) => {
          const {callGeometryRust} = await import('/src/kernel/geometry/kernel.ts')
          return callGeometryRust(op, args)
        }, request)
        assert.deepEqual(JSON.parse(JSON.stringify(result)), expected.value)
        if (fixture.startsWith('capped-')) {
          const walls = result.faces.filter(f => f.surface.degreeU === 2 || f.surface.degreeV === 2)
          assert(walls.length > 0)
          for (const wall of walls) {
            const arcs = result.loops[wall.outer].coedges.map(c => result.edges[c.edge].curve)
              .filter(curve => curve.degree === 2)
            // The same retained wall must connect the original bottom rim
            // and the new plane/cylinder intersection at the cutter cap.
            for (const z of [0, 1]) assert(arcs.some(curve => curve.controlPoints.every(p => p[2] === z)))
          }
          assert(result.vertices.every(v => v.point[0] >= -1e-10 && v.point[2] >= 0 && v.point[2] <= 1))
          assert.equal(result.bodies.length, 1)
          assert(result.shells[result.bodies[0].outerShell].closed)
        }
        console.log(browser.version(), delivery, stem, (unequal ? result.model.topology : result).faces.length, 'faces')
      }
    }
    await page.close()
  }
} finally {
  await browser?.close()
  await server.close()
}
