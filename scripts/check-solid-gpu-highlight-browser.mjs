#!/usr/bin/env node
// C4: a face chosen in the list is highlighted in a real WebGPU frame, and only that face.
// P7: the body a subtraction removes is striped, on the GPU and in the SVG fallback alike.
// Needs a machine with a GPU and a built dist/; hosted CI has no hardware adapter, so it is run by hand:
//   node node_modules/vite/bin/vite.js build && node scripts/check-solid-gpu-highlight-browser.mjs [out-dir]
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { mkdir, readFile, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { solidUi } from './browserSmokeControlModels.mjs'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'

const root = path.resolve(process.env.SMOKE_DIST ?? 'dist')
const directory = path.resolve(process.argv[2] ?? 'tmp/gpu-highlight')
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm' }
const server = createServer(async (request, response) => {
  try {
    const { pathname } = new URL(request.url, 'http://localhost')
    const file = path.resolve(root, '.' + (pathname === '/' ? '/index.html' : decodeURIComponent(pathname)))
    if (!file.startsWith(root + path.sep)) return void response.writeHead(403).end()
    response.setHeader('Content-Type', TYPES[path.extname(file)] ?? 'application/octet-stream')
    response.end(await readFile(file))
  } catch {
    response.writeHead(404).end()
  }
})
await mkdir(directory, { recursive: true })
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
const { playwright } = await loadQualificationPlaywrightPackage()
const browser = await playwright.chromium.launch({
  headless: true,
  args: [
    '--enable-unsafe-webgpu',
    '--enable-gpu',
    '--ignore-gpu-blocklist',
    ...(process.platform === 'darwin' ? ['--use-angle=metal'] : []),
  ],
  ...(process.env.CHROMIUM_EXECUTABLE ? { executablePath: process.env.CHROMIUM_EXECUTABLE } : {}),
})
// Stripes a horizontal line crosses inside the box: runs of pixels much darker than the line's brightest.
async function stripes(page, image, [left, top, right, bottom]) {
  return page.evaluate(
    async ({ image, left, top, right, bottom }) => {
      const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${image}`)).blob())
      const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d')
      context.drawImage(bitmap, 0, 0)
      const y = Math.round((top + bottom) / 2)
      const row = context.getImageData(left, y, right - left, 1).data
      const light = []
      for (let i = 0; i < row.length; i += 4) light.push(row[i] + row[i + 1] + row[i + 2])
      const threshold = Math.max(...light) * 0.6
      return light.filter((value, i) => i > 0 && value < threshold && light[i - 1] >= threshold).length
    },
    { image, left: Math.round(left), top, right: Math.round(right), bottom },
  )
}
try {
  const report = {}
  for (const colorScheme of ['light', 'dark']) {
    const page = await browser.newPage({
      viewport: { width: 1440, height: 900 },
      locale: 'ru-RU',
      reducedMotion: 'reduce',
      colorScheme,
    })
    const ui = solidUi(page)
    // Without the recording renderer there are no operation counters to wait for.
    ui.edit = async (_name, run) => {
      const before = (await ui.names()).length
      await run()
      await page.waitForFunction(count => document.querySelectorAll('li.object-row').length > count, before)
      await ui.ready()
    }
    await page.goto(`http://127.0.0.1:${server.address().port}/`)
    await ui.solid.waitFor({ timeout: 30000 })
    await ui.ready()
    const adapter = await page.evaluate(async () => {
      const found = await navigator.gpu?.requestAdapter()
      return found && !found.info?.isFallbackAdapter ? `${found.info.vendor} ${found.info.architecture}` : null
    })
    assert.ok(adapter, 'this check needs a hardware WebGPU adapter')
    await page.getByText('WebGPU · интерактивный').waitFor()

    await ui.edit('rectangle', () => ui.rectangle(0, 0, 20, 20))
    const [sketch] = await ui.names()
    await page.keyboard.press('Escape')
    await ui.pick(sketch)
    await ui.edit('extrude', () => ui.extrude(12))
    await page.keyboard.press('Escape')
    await ui.pick((await ui.names()).find(name => name !== sketch))
    await ui.solid.getByRole('button', { name: 'Грани', exact: true }).click()
    const faces = ui.solid.getByRole('combobox', { name: 'Выбрать грань', exact: true })
    await faces.locator('option', { hasText: '· 10, 10, 12 mm' }).waitFor({ state: 'attached' })
    const frame = async name => {
      await page.mouse.move(5, 5)
      await page.waitForTimeout(700)
      const image = await page.screenshot({ path: path.join(directory, `${colorScheme}-${name}.png`) })
      return image.toString('base64')
    }
    const plain = await frame('plain')
    const spread = async name => {
      const label = await faces.locator('option', { hasText: name }).textContent()
      await faces.selectOption({ label })
      const marked = await frame(label.replace(/\W+/g, '-'))
      // Pixels of the 3D pane that changed clearly, and their bounding box.
      return page.evaluate(
        async ([a, b]) => {
          const pixels = async data => {
            const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${data}`)).blob())
            const context = new OffscreenCanvas(bitmap.width, bitmap.height).getContext('2d')
            context.drawImage(bitmap, 0, 0)
            return context.getImageData(0, 0, bitmap.width, bitmap.height)
          }
          const [first, second] = [await pixels(a), await pixels(b)]
          let count = 0
          const box = [Infinity, Infinity, -Infinity, -Infinity]
          for (let y = 140; y < 760; y++)
            for (let x = 380; x < 1090; x++) {
              const i = (y * first.width + x) * 4
              let change = 0
              for (let k = 0; k < 3; k++) change += Math.abs(first.data[i + k] - second.data[i + k])
              if (change < 30) continue
              count++
              box[0] = Math.min(box[0], x)
              box[1] = Math.min(box[1], y)
              box[2] = Math.max(box[2], x)
              box[3] = Math.max(box[3], y)
            }
          return { count, box }
        },
        [plain, marked],
      )
    }
    const top = await spread('· 10, 10, 12 mm')
    const side = await spread('· 10, 0, 6 mm')
    assert.ok(top.count > 20000 && side.count > 20000, `both faces change: ${top.count}, ${side.count}`)
    // In the isometric start view the top spans the body and the front-left side only its left half.
    assert.ok(side.box[2] <= (top.box[0] + top.box[2]) / 2 + 4, `the side stays in its half: ${side.box} / ${top.box}`)
    assert.ok(side.box[1] > top.box[1] + 50, 'the side starts below the top face')
    // Hue alone is not enough: the outline carries the choice, dashed when the face looks away.
    const outline = page.locator('[data-face-outline]')
    assert.equal(await outline.count(), 1)
    assert.equal(await outline.getAttribute('stroke-dasharray'), null)
    const hidden = await spread('· 10, 10, 0 mm')
    assert.ok(await outline.getAttribute('stroke-dasharray'), 'a face turned away has a dashed outline')
    assert.ok(hidden.count > 1000, `a hidden face is still marked: ${hidden.count}`)
    report[colorScheme] = { adapter, top, side, hidden }
    await page.close()

    // SVG goes first: its polygons also tell where the bodies are in the identical GPU view.
    let boxes = []
    for (const backend of ['svg', 'webgpu']) {
      const page = await browser.newPage({
        viewport: { width: 1440, height: 900 },
        locale: 'ru-RU',
        reducedMotion: 'reduce',
        colorScheme,
      })
      if (backend === 'svg')
        await page.addInitScript(() => Object.defineProperty(Navigator.prototype, 'gpu', { get: () => undefined }))
      const ui = solidUi(page)
      ui.edit = async (_name, run) => {
        const before = (await ui.names()).length
        await run()
        await page.waitForFunction(count => document.querySelectorAll('li.object-row').length > count, before)
        await ui.ready()
      }
      await page.goto(`http://127.0.0.1:${server.address().port}/`)
      await ui.solid.waitFor({ timeout: 30000 })
      await ui.ready()
      const bodies = []
      for (const x of [0, 24]) {
        const known = await ui.names()
        await ui.edit('rectangle', () => ui.rectangle(x, 0, 16, 16))
        const sketch = (await ui.names()).find(name => !known.includes(name))
        await page.keyboard.press('Escape')
        await ui.pick(sketch)
        await ui.edit('extrude', () => ui.extrude(12))
        bodies.push((await ui.names()).find(name => !known.includes(name) && name !== sketch))
        await page.keyboard.press('Escape')
      }
      await ui.pick(...bodies)
      await ui.command('Вычесть: A − B')
      await page.mouse.move(5, 5)
      await page.waitForTimeout(700)
      const image = (
        await page.screenshot({ path: path.join(directory, `${colorScheme}-subtract-${backend}.png`) })
      ).toString('base64')
      const drawn = await page.evaluate(() => {
        const found = {}
        for (const polygon of document.querySelectorAll('polygon[data-body]')) {
          const { left, top, right, bottom } = polygon.getBoundingClientRect()
          const box = (found[polygon.dataset.body] ??= [Infinity, Infinity, -Infinity, -Infinity])
          box[0] = Math.min(box[0], left)
          box[1] = Math.min(box[1], top)
          box[2] = Math.max(box[2], right)
          box[3] = Math.max(box[3], bottom)
        }
        return Object.values(found)
      })
      assert.equal(drawn.length, backend === 'svg' ? 2 : 0, `${backend} is the display under test`)
      if (backend === 'svg') boxes = drawn
      const counts = await Promise.all(boxes.map(box => stripes(page, image, box)))
      assert.ok(counts[0] === 0 && counts[1] >= 5, `only the removed body is striped (${backend}): ${counts}`)
      report[`${colorScheme}-${backend}`] = { boxes, counts }
      await page.close()
    }
  }
  await writeFile(path.join(directory, 'report.json'), JSON.stringify(report, null, 2) + '\n')
  console.log(JSON.stringify(report))
} finally {
  await browser.close()
  server.close()
}
