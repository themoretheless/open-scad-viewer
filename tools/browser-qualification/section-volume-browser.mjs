// Run after packaging the kernel, passing the native inspect-request executable.
import assert from 'node:assert/strict'
import {execFileSync} from 'node:child_process'
import {readFile} from 'node:fs/promises'
import {createServer} from 'vite'
import {chromium} from 'playwright'

const [native] = process.argv.slice(2)
const fixture = async name => JSON.parse(await readFile(new URL(
  '../../crates/brep-core/tests/fixtures/rational-stock-rim/' + name + '.json', import.meta.url)))
const request = {op:'brep_sew_section_boolean', operation:'intersection', targetFace:1,
  toleranceUv:1e-8, source:await fixture('source'), target:await fixture('stock')}
const server = await createServer({configFile:false,logLevel:'error',server:{host:'127.0.0.1',port:0}})
let browser
try {
  await server.listen()
  browser = await chromium.launch(process.env.CHROMIUM_EXECUTABLE ? {executablePath:process.env.CHROMIUM_EXECUTABLE} : {})
  for (const [width,delivery,budget] of [[1,'network'],[0.01,'embedded'],[0.01,'embedded',4096],[0.01,'network',32768]]) {
    const page = await browser.newPage()
    await page.route('**/__volume', route => route.fulfill({contentType:'text/html',body:'<!doctype html><title>Section volume</title>'}))
    await page.goto(new URL('/__volume',server.resolvedUrls.local[0]).href)
    const input = {...request,volumeToleranceMm3:width,...(budget ? {volumeEvaluationsPerFace:budget} : {})}
    const expected = JSON.parse(execFileSync(native,{input:JSON.stringify(input),encoding:'utf8',maxBuffer:32<<20}))
    assert.equal(expected.ok,true,JSON.stringify(expected.error))
    const actual = await page.evaluate(async ({input,delivery}) => {
      const kernel = await import('/src/kernel/geometry/kernel.ts')
      if (delivery === 'network') {
        const {setOptionalWasmCompiler} = await import('/src/kernel/wasmCompilation.ts')
        const {compileStreamingWasm} = await import('/src/kernel/wasmStreaming.ts')
        setOptionalWasmCompiler(async (...args) => {
          const module = await compileStreamingWasm(...args)
          if (!module) throw new Error('Network WASM unavailable')
          return module
        })
      }
      await kernel.warmGeometryKernel()
      const {op,...payload} = input
      return kernel.callGeometryRust(op,payload)
    },{input,delivery})
    assert.deepEqual(actual,expected.value)
    const {signedBoundsMm3:[lo,hi],toleranceMet,divisions} = actual.boundaryVolume
    assert.ok(lo > 0 && hi >= lo)
    assert.equal(toleranceMet,hi-lo <= width)
    assert.equal(toleranceMet,width === 1 || budget === 32768)
    if (budget) {
      assert.equal(actual.boundaryVolume.evaluationsPerFaceLimit,budget)
      assert.ok(hi - lo < (budget === 4096 ? 0.035 : 0.01))
    }
    if (width === 1) assert.ok(divisions <= 16)
    else assert.ok(hi - lo < 0.26)
    console.log(browser.version(),{delivery,width,budget,lo,hi,toleranceMet,divisions})
    await page.close()
  }
} finally {
  await browser?.close()
  await server.close()
}
