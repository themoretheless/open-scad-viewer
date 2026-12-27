// P5: pixel comparison of interface surfaces with the baselines of the running platform.
// Linux pictures can also be taken without CI: in the image of the pinned Playwright release, once it
// has the monospaced font of the runner, DejaVu Sans Mono.
import assert from 'node:assert/strict'
import path from 'node:path'
import { mkdir, readFile, writeFile } from 'node:fs/promises'

const BASELINES = path.resolve('tests/browser/baselines')
// Fraction of pixels allowed to differ by more than CHANNEL_THRESHOLD in any channel.
const PIXEL_TOLERANCE = 0.01
const CHANNEL_THRESHOLD = 48
const SETTLE_MS = 10000

/** The surface once two shots in a row agree: panels load and paint in steps. */
async function settledShot(page, surface) {
  const shot = () => surface.screenshot({ animations: 'disabled', caret: 'hide' })
  await page.evaluate(() => document.fonts.ready)
  const until = Date.now() + SETTLE_MS
  let last = await shot()
  while (Date.now() < until) {
    await page.waitForTimeout(250)
    const next = await shot()
    if (next.equals(last)) return next
    last = next
  }
  throw new Error(`the surface keeps changing for ${SETTLE_MS} ms`)
}

const difference = (page, actual, expected) =>
  page.evaluate(
    async ([a, b, threshold]) => {
      const decode = async base64 => {
        const bytes = Uint8Array.from(atob(base64), c => c.charCodeAt(0))
        const bitmap = await createImageBitmap(new Blob([bytes], { type: 'image/png' }))
        const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d')
        context.drawImage(bitmap, 0, 0)
        return context.getImageData(0, 0, bitmap.width, bitmap.height)
      }
      const [x, y] = await Promise.all([decode(a), decode(b)])
      if (x.width !== y.width || x.height !== y.height)
        return { sizeMismatch: [x.width, x.height, y.width, y.height], ratio: 1 }
      let differing = 0
      for (let i = 0; i < x.data.length; i += 4)
        if ([0, 1, 2, 3].some(c => Math.abs(x.data[i + c] - y.data[i + c]) > threshold)) differing++
      return { ratio: differing / (x.width * x.height), width: x.width, height: x.height }
    },
    [actual.toString('base64'), expected.toString('base64'), CHANNEL_THRESHOLD],
  )

/**
 * Compares a surface with `<name>-<platform>.png`, or records it when the platform has no
 * baseline yet. Font rasterization differs per OS, so each platform keeps its own.
 */
export async function compareSurface({ page, surface, name, directory, updateBaseline }) {
  const file = `${name}-${process.platform}.png`
  const baselineFile = path.join(BASELINES, file)
  const baseline = path.relative(process.cwd(), baselineFile)
  const actual = await settledShot(page, surface)
  await writeFile(path.join(directory, file), actual)
  if (updateBaseline) {
    await mkdir(BASELINES, { recursive: true })
    await writeFile(baselineFile, actual)
    return { baseline, status: 'updated' }
  }
  const expected = await readFile(baselineFile).catch(error => {
    if (error.code === 'ENOENT') return null
    throw error
  })
  if (!expected) {
    console.warn(`No visual baseline for ${process.platform}; captured ${path.join(directory, file)}`)
    return { baseline, status: 'missing-baseline' }
  }
  const comparison = await difference(page, actual, expected)
  assert.ok(!comparison.sizeMismatch, `${name}: visual fixture size changed: ${comparison.sizeMismatch}`)
  assert.ok(
    comparison.ratio <= PIXEL_TOLERANCE,
    `${name}: visual fixture differs in ${(comparison.ratio * 100).toFixed(2)}% of pixels`,
  )
  return { baseline, status: 'compared', ...comparison }
}
