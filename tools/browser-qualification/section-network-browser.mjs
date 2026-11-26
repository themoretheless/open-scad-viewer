// Run from the project root with the JSON emitted by section_network_bridge_input.
import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
import {createServer} from 'vite'
import {chromium} from 'playwright'

const fixture = JSON.parse(await readFile(process.argv[2], 'utf8'))
const server = await createServer({configFile:false, logLevel:'error', server:{host:'127.0.0.1',port:0}})
let browser
try {
  await server.listen()
  browser = await chromium.launch({...(process.env.CHROMIUM_EXECUTABLE ? {executablePath:process.env.CHROMIUM_EXECUTABLE} : {})})
  for (const delivery of ['network', 'embedded']) {
    const page = await browser.newPage()
    await page.route('**/__section', route => route.fulfill({contentType:'text/html',body:'<!doctype html><title>Section Boolean</title>'}))
    await page.goto(new URL('/__section',server.resolvedUrls.local[0]).href)
    const rows = await page.evaluate(async ({delivery,fixture}) => {
      const kernel = await import('/src/kernel/geometry/kernel.ts')
      if (delivery === 'network') {
        const {setOptionalWasmCompiler} = await import('/src/kernel/wasmCompilation.ts')
        const {compileStreamingWasm} = await import('/src/kernel/wasmStreaming.ts')
        setOptionalWasmCompiler(async (...args) => {
          const module = await compileStreamingWasm(...args)
          if (!module) throw new Error('Verified network delivery failed')
          return module
        })
      }
      await kernel.warmGeometryKernel()
      return ['intersection','difference','reverseDifference','union','xor'].map(operation => {
        const {model,signedBoundaryVolumeMm3} = kernel.callGeometryRust('brep_sew_section_boolean',
          {...fixture,operation,toleranceUv:1e-8})
        const uses = model.edges.map(() => [0,0])
        for (const shell of model.shells) {
          if (!shell.closed) throw new Error('Open shell')
          for (const faceUse of shell.faces) {
            const face = model.faces[faceUse.face]
            for (const wire of [face.outer,...face.holes]) for (const coedge of model.loops[wire].coedges)
              uses[coedge.edge][Number(coedge.reversed !== faceUse.reversed)]++
          }
        }
        if (!uses.length || uses.some(([a,b]) => a !== 1 || b !== 1)) throw new Error('Unpaired boundary')
        return [signedBoundaryVolumeMm3,model.bodies.length]
      })
    }, {delivery,fixture})
    assert.deepEqual(rows,[['11/32',1],['21/32',1],['13/32',1],['45/32',1],['17/16',2]])
    console.log(delivery,browser.version(),JSON.stringify(rows))
    await page.close()
  }
} finally {
  await browser?.close()
  await server.close()
}
