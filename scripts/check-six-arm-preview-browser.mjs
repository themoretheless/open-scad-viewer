import assert from 'node:assert/strict'
import {readFile} from 'node:fs/promises'
import {loadQualificationPlaywrightPackage} from './qualificationPlaywrightPackage.mjs'

const [url, stockPath, nativePath] = process.argv.slice(2)
assert(url && stockPath && nativePath, 'Provide a Vite URL, stock JSON and native bridge response')
const [model, reference] = await Promise.all([stockPath, nativePath].map(async path =>
  JSON.parse(await readFile(path, 'utf8'))))
const {playwright} = await loadQualificationPlaywrightPackage()
const browser = await playwright.chromium.launch({headless: true})
try {
  const page = await browser.newPage()
  await page.goto(new URL('/favicon.ico',url).href)
  const result = await page.evaluate(async request => {
    const {computeSixArmPreview} = await import('/src/kernel/mainSolidWorker.ts')
    const run = args => computeSixArmPreview(args,{timeoutMs:120000})
    const valid = await run(request)
    let error
    try {
      await run({...request,arms:request.arms.map(() => request.arms[0])})
    } catch (cause) {
      error = String(cause)
    }
    const controller = new AbortController()
    const pending = computeSixArmPreview(request,{signal:controller.signal})
    controller.abort()
    let cancelled
    try { await pending } catch (cause) { cancelled = cause.code }
    const retried = await run(request)
    return {valid,error,cancelled,retried}
  }, {model,arms:reference.arms})
  assert.deepEqual(result.valid,reference)
  assert.equal(result.cancelled,'CAD_CANCELLED')
  assert.deepEqual(result.retried,reference)
  assert.match(result.error,/Repeated selected corner arm/)
  console.log('Browser worker matched the native result and rejected a repeated arm.')
} finally {
  await browser.close()
}
