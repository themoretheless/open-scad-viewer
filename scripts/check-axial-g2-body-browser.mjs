import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { createServer } from 'node:http'
import { readFile, mkdir, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'
const [fixture, directory] = process.argv.slice(2)
assert(fixture && directory, 'Expected native runout model JSON and output directory')
const root = path.resolve(process.env.SOLID_QUALIFICATION_DIST ?? 'dist')
const native = JSON.parse(await readFile(fixture, 'utf8'))
const { faces } = native
const inputs = {
  version: 1,
  sketches: [],
  bodies: [],
  surfaces: [4, 1, 2, 3].map((face, i) => ({
    id: 'input' + i,
    name: ['Support A', 'Support B', 'Wall A', 'Wall B'][i],
    surface: faces[face].surface,
    segmentsU: 12,
    segmentsV: 12,
  })),
}
await mkdir(directory, { recursive: true })
const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost'),
      file = path.resolve(root, '.' + (url.pathname === '/' ? '/index.html' : decodeURIComponent(url.pathname)))
    if (!file.startsWith(root + path.sep)) {
      res.writeHead(403).end()
      return
    }
    res.setHeader(
      'Content-Type',
      file.endsWith('.html')
        ? 'text/html'
        : file.endsWith('.js')
          ? 'text/javascript'
          : file.endsWith('.css')
            ? 'text/css'
            : file.endsWith('.wasm')
              ? 'application/wasm'
              : 'application/octet-stream',
    )
    res.end(await readFile(file))
  } catch {
    res.writeHead(404).end()
  }
})
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
const { playwright } = await loadQualificationPlaywrightPackage()
const browser = await playwright.chromium.launch({
  headless: true,
  args: ['--enable-unsafe-webgpu', '--use-angle=metal'],
})
const page = await browser.newPage({ acceptDownloads: true, viewport: { width: 1440, height: 1000 } })
try {
  // Fail exactly one completed preview at the worker boundary. Retry must
  // rebuild from the same four inputs and return the native body.
  await page.addInitScript(() => {
    const NativeWorker = window.Worker
    window.Worker = class extends NativeWorker {
      constructor(...args) {
        super(...args)
        this.addEventListener('message', event => {
          const reply = event.data
          if (
            (!window.failAxialPreview && !window.holdAxialPreview) ||
            reply?.kind !== 'surfaceBuild' ||
            !reply.ok ||
            !reply.result?.document?.bodies?.length
          )
            return
          event.stopImmediatePropagation()
          if (window.holdAxialPreview) {
            window.holdAxialPreview = false
            window.releaseAxialPreview = () => {
              delete window.releaseAxialPreview
              this.dispatchEvent(new MessageEvent('message', { data: reply }))
            }
            return
          }
          window.failAxialPreview = false
          this.dispatchEvent(
            new MessageEvent('message', {
              data: {
                ...reply,
                ok: false,
                error: { code: 'CAD_TRANSPORT', name: 'Error', message: 'Transient preview failure' },
              },
            }),
          )
        })
      }
    }
  })
  await page.goto('http://127.0.0.1:' + server.address().port)
  await page.getByRole('button', { name: 'Solid', exact: true }).click()
  const bar = page.locator('#solid-topbar-slot'),
    menu = bar.locator('summary[title="Файл"]')
  await menu.click()
  await bar
    .locator('input[accept=".json,application/json"]')
    .setInputFiles({ name: 'inputs.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(inputs)) })
  await menu.click()
  const solid = page.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
  async function savedDocument(name) {
    if (!(await menu.evaluate(e => e.parentElement.open))) await menu.click()
    const pending = page.waitForEvent('download')
    await bar.getByRole('button', { name: 'Скачать проект JSON', exact: true }).click()
    const file = path.join(directory, name + '.json')
    await (await pending).saveAs(file)
    await menu.click()
    return JSON.parse(await readFile(file, 'utf8'))
  }
  async function begin(order = [0, 1, 2, 3]) {
    await page.keyboard.press('ControlOrMeta+k')
    const search = page.getByRole('combobox', { name: 'Search commands / Поиск команд' })
    await search.fill('Концевой переход G2')
    const option = page.getByRole('option').filter({ hasText: 'Концевой переход G2' }).first()
    await option.click()
    const mode = solid.getByLabel('Замкнутое тело с торцами поперёк X', { exact: true })
    await mode.check()
    for (const [i, label] of ['Первая опора', 'Вторая опора', 'Первая стенка', 'Вторая стенка'].entries()) {
      await solid.getByLabel(label, { exact: true }).selectOption('input' + order[i])
    }
  }
  const apply = solid.getByRole('button', { name: 'Готово · Enter', exact: true })
  await begin([0, 1, 3, 2])
  await solid.getByText('Не удалось замкнуть торец.', { exact: false }).first().waitFor()
  assert.ok(await apply.isDisabled())
  await solid.getByLabel('Первая стенка', { exact: true }).selectOption('input2')
  await solid.getByLabel('Вторая стенка', { exact: true }).selectOption('input3')
  await page.waitForFunction(el => !el.disabled, await apply.elementHandle())
  await solid.getByRole('button', { name: 'Отмена · Esc', exact: true }).click()
  const cancelled = await savedDocument('cancelled')
  assert.equal(cancelled.bodies.length, 0)
  assert.equal(cancelled.surfaces.length, 4)
  await page.evaluate(() => {
    window.holdAxialPreview = true
  })
  await begin()
  await page.waitForFunction(() => typeof window.releaseAxialPreview === 'function')
  await solid.getByRole('button', { name: 'Отмена · Esc', exact: true }).click()
  await page.evaluate(() => window.releaseAxialPreview())
  assert.deepEqual(await savedDocument('late-cancelled'), cancelled)
  await page.evaluate(() => {
    window.failAxialPreview = true
  })
  await begin()
  await solid.getByRole('button', { name: 'Повторить вычисление', exact: true }).click()
  await apply.click()
  await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
  await solid.getByRole('button', { name: 'G2', exact: true }).click()
  const committed = await savedDocument('committed')
  assert.equal(committed.bodies.length, 1)
  assert.deepEqual(committed.bodies[0].brep, native)
  await bar.getByRole('button', { name: '↶', exact: true }).click()
  await solid.getByRole('button', { name: 'G2', exact: true }).waitFor({ state: 'detached' })
  assert.deepEqual(await savedDocument('undone'), cancelled)
  await bar.getByRole('button', { name: '↷', exact: true }).click()
  await solid.getByRole('button', { name: 'G2', exact: true }).waitFor()
  assert.deepEqual(await savedDocument('redone'), committed)
  await bar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
  await page.reload()
  await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
  await solid.getByRole('button', { name: 'G2', exact: true }).click()
  assert.deepEqual(await savedDocument('reloaded'), committed)
  const button = bar.getByRole('button', { name: 'STEP выбранного тела · текущая геометрия', exact: true })
  if (!(await menu.evaluate(e => e.parentElement.open))) await menu.click()
  const ev = page.waitForEvent('download', { timeout: 30000 })
  await Promise.all([ev.then(d => d.saveAs(path.join(directory, 'transition.step'))), button.click()])
  const digest = data => createHash('sha256').update(data).digest('hex')
  const stepSha = digest(await readFile(path.join(directory, 'transition.step')))
  const wasmSha = digest(await readFile(path.join(root, 'wasm/geometry-kernel.wasm')))
  // Independent nominal frustum dimensions of this specific native fixture.
  const volumeMm3 = (2 * (8 + 727 / 105) * (17 ** 2 + 17 * 19 + 19 ** 2)) / (3 * 256)
  await writeFile(
    path.join(directory, 'manifest.json'),
    JSON.stringify(
      {
        wasmSha256: wasmSha,
        toleranceMm: 1e-6,
        relativeVolumeTolerance: 1e-8,
        parts: [
          {
            name: 'axial-runout',
            file: 'transition.step',
            sha256: stepSha,
            expected: {
              solids: 1,
              boundsMm: [
                [1, -0.75, 0],
                [3, 4, 4.75],
              ],
              volumeMm3,
            },
          },
        ],
      },
      null,
      2,
    ),
  )
} finally {
  await writeFile(path.join(directory, 'scene.txt'), await page.locator('body').innerText())
  await browser.close()
  server.close()
}
