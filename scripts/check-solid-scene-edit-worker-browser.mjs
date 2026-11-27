import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { createServer } from 'node:http'
import { readFile, mkdir, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'
const root = path.resolve(process.env.SOLID_QUALIFICATION_DIST ?? 'dist'),
  directory = path.resolve(process.argv[2] ?? '/tmp/solid-profile-offset')
const keyboard = process.argv.includes('--keyboard'),
  theme = process.argv.find(a => a.startsWith('--theme='))?.slice(8) ?? 'system'
assert.ok(['system', 'dark', 'light', 'nord', 'solarized'].includes(theme))
const groupedColours = process.argv.includes('--grouped-colours')
const nestedGroups = process.argv.includes('--nested-groups')
assert.ok(!nestedGroups || groupedColours, 'Nested group qualification requires --grouped-colours')
assert.ok(
  !groupedColours || process.argv.includes('--absolute-placement'),
  'Grouped colour qualification requires --absolute-placement',
)
await mkdir(directory, { recursive: true })
const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost')
    if (url.pathname === '/favicon.ico' || url.pathname === '/__openscada/mcp-editor') {
      res.writeHead(204).end()
      return
    }
    const file = path.resolve(root, '.' + (url.pathname === '/' ? '/index.html' : decodeURIComponent(url.pathname)))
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
let browser, page
const renderErrors = []
try {
  const { playwright } = await loadQualificationPlaywrightPackage()
  browser = await playwright.chromium.launch({
    headless: process.env.SOLID_GPU_HEADED !== '1',
    args: ['--enable-unsafe-webgpu'],
    ...(process.env.CHROMIUM_EXECUTABLE ? { executablePath: process.env.CHROMIUM_EXECUTABLE } : {}),
  })
  page = await browser.newPage({ acceptDownloads: true })
  page.on('pageerror', e => renderErrors.push(String(e)))
  page.on('console', m => {
    if (m.type() === 'error') renderErrors.push(m.location().url + ': ' + m.text())
  })
  await page.addInitScript(() => {
    window.__sceneEditRequests = 0
    window.__holdTransform = false
    window.__lateTransform = null
    window.__transformTerminated = false
    const NativeWorker = window.Worker
    window.Worker = class extends NativeWorker {
      postMessage(message, ...args) {
        if (message?.job?.kind === 'sceneEdit') {
          window.__sceneEditRequests++
          if (window.__holdTransform && message.job.options?.operation === 'transform') {
            this.held = true
            const callback = this.onmessage
            this.onmessage = event => {
              if (event.data?.ok === true && message.job.options.x === 5)
                window.__lateTransform = () => callback?.call(this, event)
            }
          }
        }
        return super.postMessage(message, ...args)
      }
      terminate() {
        if (this.held) window.__transformTerminated = true
        return super.terminate()
      }
    }
    if (!navigator.gpu) return
    const request = navigator.gpu.requestAdapter.bind(navigator.gpu)
    navigator.gpu.requestAdapter = async (...args) => {
      const adapter = await request(...args)
      if (adapter) {
        const make = adapter.requestDevice.bind(adapter)
        adapter.requestDevice = async (...args) => {
          const device = await make(...args)
          window.__qualificationGpuDevice = device
          return device
        }
      }
      return adapter
    }
  })
  const origin = `http://127.0.0.1:${server.address().port}`
  await page.goto(origin)
  if (theme !== 'system') await page.getByRole('combobox', { name: 'Тема', exact: true }).selectOption(theme)
  let tabPresses = 0
  async function tabTo(locator) {
    for (let i = 0; i < 250; i++) {
      if (await locator.evaluate(el => el === document.activeElement)) return
      await page.keyboard.press('Tab')
      tabPresses++
    }
    throw Error(
      'Target is unreachable through sequential Tab navigation: ' + (await locator.getAttribute('aria-label')),
    )
  }
  async function activate(locator) {
    await locator.waitFor({ state: 'visible' })
    await page.waitForFunction(e => !e.disabled, await locator.elementHandle())
    if (keyboard) {
      await tabTo(locator)
      await page.keyboard.press('Enter')
    } else await locator.click()
  }
  const solid = page.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
  let downloads = 0
  const menu = solid.locator('summary[title="Файл"]')
  async function openMenu() {
    if (await menu.evaluate(e => !e.parentElement.open)) await activate(menu)
  }
  async function download(label, file, json = true) {
    await solid.getByRole('status', { name: 'history-restore', exact: true }).waitFor({ state: 'hidden' })
    await openMenu()
    const pending = page.waitForEvent('download', { timeout: 20000 })
    await activate(solid.getByRole('button', { name: label, exact: true }))
    const item = await pending
    assert.equal(await item.failure(), null)
    await item.saveAs(path.join(directory, file))
    downloads++
    if (keyboard) {
      await page.keyboard.press('Escape')
      assert.equal(await menu.evaluate(e => e.parentElement.open), false)
      assert.equal(await menu.evaluate(e => e === document.activeElement), true)
    }
    const text = await readFile(path.join(directory, file), 'utf8')
    return json ? JSON.parse(text) : text
  }
  const original = { version: 1, sketches: [], bodies: [] }
  await openMenu()
  await solid
    .locator('input[accept=".json,application/json"]')
    .setInputFiles({ name: 'empty.json', mimeType: 'application/json', buffer: Buffer.from(JSON.stringify(original)) })
  if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
  async function command(name) {
    await page.keyboard.press('Control+k')
    const search = page.getByRole('combobox', { name: 'Search commands / Поиск команд' })
    if (keyboard) {
      await tabTo(search)
      await page.keyboard.insertText(name)
      await page.keyboard.press('Enter')
    } else {
      await search.fill(name)
      await search.press('Enter')
    }
  }
  async function input(locator, value) {
    if (keyboard) {
      await tabTo(locator)
      await page.keyboard.press('ControlOrMeta+A')
      await page.keyboard.insertText(value)
    } else await locator.fill(value)
  }
  const apply = solid.getByRole('button', { name: 'Готово · Enter', exact: true })
  await command('Box')
  await solid.getByText('Куб · 3D', { exact: true }).waitFor({ state: 'visible' })
  await solid.getByRole('status', { name: 'primitive-build', exact: true }).waitFor({ state: 'hidden' })
  await command('Create linked instance')
  await activate(apply)
  const placementStep = process.argv.includes('--placement-step')
  if (placementStep || process.argv.includes('--instance-placement') || process.argv.includes('--absolute-placement')) {
    await solid.getByText('Куб · 3D · instance', { exact: true }).waitFor({ state: 'visible' })
    const created = await download('Скачать проект JSON', 'instance-created.json')
    if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
    const linked = created.bodies.find(body => body.instance)
    assert.ok(linked)
    const absolute = process.argv.includes('--absolute-placement')
    await command(absolute ? 'Place instance' : 'Transform instance')
    await input(solid.getByLabel(/^X/), '7')
    await activate(apply)
    const expectedMatrix = structuredClone(linked.instance.matrix)
    if (absolute) expectedMatrix[0][3] = 7
    else expectedMatrix[0][3] += 7
    let placed, actual
    for (let attempt = 0; attempt < 10; attempt++) {
      placed = await download('Скачать проект JSON', 'instance-placed.json')
      actual = placed.bodies.find(body => body.id === linked.id)
      if (actual?.instance?.matrix[0][3] === expectedMatrix[0][3]) break
      await page.waitForTimeout(500)
    }
    assert.deepEqual(
      placed.bodies.find(body => !body.instance),
      created.bodies.find(body => !body.instance),
    )
    assert.ok(actual?.instance, 'Updated linked occurrence is missing')
    assert.equal(actual.instance.sourceId, linked.instance.sourceId)
    assert.deepEqual(actual.instance.matrix, expectedMatrix)
    assert.equal(actual.mesh, undefined, 'Compact export stores linked placement rather than duplicate geometry')
    if (placementStep) await download('STEP сборки · тела и группы', 'instance-placed.step', false)
    if (groupedColours) {
      if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
      const pick = async name => {
        await activate(solid.getByRole('tab', { name: 'Сцена', exact: true }))
        await activate(solid.getByRole('button', { name, exact: true }))
      }
      const paint = async (name, color) => {
        await pick(name)
        await activate(solid.getByRole('tab', { name: 'Свойства', exact: true }))
        await solid.getByLabel('Цвет материала', { exact: true }).fill(color)
        await solid.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
      }
      await paint(created.bodies.find(body => !body.instance).name, '#ff0000')
      await paint(linked.name, '#0000ff')
      await activate(solid.getByRole('button', { name: 'Новая группа', exact: true }))
      await solid
        .getByLabel('Активная группа', { exact: true })
        .locator('option[value="Группа 1"]')
        .waitFor({ state: 'attached' })
      await solid.getByLabel('Активная группа', { exact: true }).selectOption('Группа 1')
      await activate(solid.getByRole('button', { name: 'Перенести выбор', exact: true }))
      let grouped
      for (let attempt = 0; attempt < 10; attempt++) {
        grouped = await download('Скачать проект JSON', 'instance-grouped.json')
        if (grouped.bodies.find(body => body.id === linked.id)?.group === 'Группа 1') break
        await page.waitForTimeout(500)
      }
      assert.deepEqual(
        grouped.bodies.map(body => body.material?.color),
        ['#ff0000', '#0000ff'],
      )
      assert.equal(grouped.bodies.find(body => body.id === linked.id).group, 'Группа 1')
      assert.deepEqual(grouped.bodies.find(body => body.id === linked.id).instance.matrix, expectedMatrix)
      if (nestedGroups) {
        if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
        await activate(solid.getByRole('tab', { name: 'Сцена', exact: true }))
        await activate(solid.getByRole('button', { name: 'Новая группа', exact: true }))
        await activate(solid.getByRole('button', { name: 'Активная группа: Группа 1', exact: true }))
        await activate(solid.getByText('Иерархия и преобразование группы', { exact: true }))
        await solid.getByLabel('Родительская группа', { exact: true }).selectOption('Группа 2')
        let nested
        for (let attempt = 0; attempt < 10; attempt++) {
          nested = await download('Скачать проект JSON', 'instance-nested.json')
          if (nested.groups?.some(group => group.name === 'Группа 1' && group.parent === 'Группа 2')) break
          await page.waitForTimeout(500)
        }
        assert.ok(nested.groups?.some(group => group.name === 'Группа 1' && group.parent === 'Группа 2'))
        if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
        await activate(solid.getByRole('button', { name: 'Активная группа: Группа 2', exact: true }))
        const panel = solid.getByText('Иерархия и преобразование группы', { exact: true })
        if (await panel.evaluate(element => !element.parentElement.open)) await activate(panel)
        await solid.getByLabel('Сдвиг группы X', { exact: true }).fill('3')
        await activate(solid.getByRole('button', { name: 'Преобразовать группу', exact: true }))
        let moved
        for (let attempt = 0; attempt < 10; attempt++) {
          moved = await download('Скачать проект JSON', 'instance-group-moved.json')
          if (moved.bodies.find(body => body.id === linked.id)?.instance?.matrix[0][3] === 10) break
          await page.waitForTimeout(500)
        }
        assert.equal(moved.bodies.find(body => body.id === linked.id)?.instance?.matrix[0][3], 10)
        assert.deepEqual(
          moved.bodies.find(body => !body.instance),
          grouped.bodies.find(body => !body.instance),
        )
        if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
        await activate(solid.getByRole('button', { name: '↶', exact: true }))
        assert.deepEqual(await download('Скачать проект JSON', 'instance-nested-undo.json'), nested)
        if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
        await activate(solid.getByRole('button', { name: '↷', exact: true }))
        assert.deepEqual(await download('Скачать проект JSON', 'instance-nested-redo.json'), moved)
        await solid.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
        await page.reload()
        assert.deepEqual(await download('Скачать проект JSON', 'instance-nested-reloaded.json'), moved)
        await download('STEP сборки · тела и группы', 'instance-nested.step', false)
      } else await download('STEP сборки · тела и группы', 'instance-grouped.step', false)
      assert.deepEqual(renderErrors, [])
      const wasmSha256 = createHash('sha256')
        .update(await readFile(path.join(root, 'wasm/geometry-kernel.wasm')))
        .digest('hex')
      const report = {
        browser: browser.version(),
        wasmSha256,
        downloads,
        group: 'Группа 1',
        nestedGroups,
        offsetXmm: expectedMatrix[0][3] + (nestedGroups ? 3 : 0),
        undoRedoReload: nestedGroups,
      }
      await writeFile(path.join(directory, 'grouped-colours-browser.json'), JSON.stringify(report, null, 2) + '\n')
    } else {
      if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
      await activate(solid.getByRole('button', { name: '↶', exact: true }))
      await solid.getByRole('status', { name: 'history-restore', exact: true }).waitFor({ state: 'hidden' })
      await solid.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
      assert.deepEqual(await download('Скачать проект JSON', 'instance-placement-undone.json'), created)
      if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
    }
  }
  if (!groupedColours) {
    await command('Select instance source')
    const before = await download('Скачать проект JSON', 'before.json')
    assert.equal(before.bodies.length, 2)
    if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
    await page.evaluate(() => (window.__holdTransform = true))
    await command('Transform selection')
    await input(solid.getByLabel(/^X/), '5')
    await page.waitForFunction(() => typeof window.__lateTransform === 'function')
    if (process.argv.includes('--invalid-input')) {
      await page.evaluate(() => (window.__transformTerminated = false))
      await input(solid.getByLabel(/^X/), '-')
      assert.equal(await solid.getByLabel(/^X/).getAttribute('aria-invalid'), 'true')
      if (process.argv.includes('--field-errors')) {
        const field = solid.getByLabel('X', { exact: true })
        const errorId = await field.getAttribute('aria-errormessage')
        assert.ok(errorId)
        assert.ok((await field.getAttribute('aria-describedby')).split(' ').includes(errorId))
        assert.equal(await page.locator('[id="' + errorId + '"]').innerText(), 'Введите конечное число')
      }
      await page.waitForFunction(() => window.__transformTerminated)
      await page.evaluate(() => window.__lateTransform())
      assert.equal(await solid.locator('[data-preview-body]').count(), 0)
      assert.equal(await apply.isDisabled(), true)
      if (process.argv.includes('--field-errors')) {
        const field = solid.getByLabel('X', { exact: true }),
          errorId = await field.getAttribute('aria-errormessage')
        await input(field, '5')
        assert.equal(await field.getAttribute('aria-invalid'), 'false')
        assert.equal(await field.getAttribute('aria-errormessage'), null)
        assert.equal(await field.getAttribute('aria-describedby'), null)
        assert.equal(await page.locator('[id="' + errorId + '"]').count(), 0)
      }
    }
    await page.keyboard.press('Escape')
    await page.waitForFunction(() => window.__transformTerminated)
    await page.evaluate(() => {
      window.__holdTransform = false
      window.__lateTransform()
    })
    assert.deepEqual(await download('Скачать проект JSON', 'cancelled.json'), before)
    if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
    await command('Transform selection')
    await input(solid.getByLabel(/^X/), '5')
    await apply.click({ trial: true })
    assert.deepEqual(
      new Set(
        await solid
          .locator('[data-preview-body]')
          .evaluateAll(nodes => nodes.map(n => n.getAttribute('data-preview-body'))),
      ),
      new Set(before.bodies.map(b => b.id)),
    )
    const requests = await page.evaluate(() => window.__sceneEditRequests)
    assert.ok(requests > 0)
    await page.screenshot({ path: path.join(directory, 'scene-edit-preview.png') })
    await activate(apply)
    assert.equal(await page.evaluate(() => window.__sceneEditRequests), requests)
    const changed = await download('Скачать проект JSON', 'transformed.json')
    assert.equal(changed.bodies.length, 2)
    assert.equal(changed.bodies[0].id, before.bodies[0].id)
    assert.equal(changed.bodies[1].id, before.bodies[1].id)
    assert.equal(changed.bodies[1].instance.sourceId, changed.bodies[0].id)
    if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
    const step = await download('STEP выбранного тела · текущая геометрия', 'browser-transform.step', false)
    await writeFile(
      path.join(directory, 'manifest.json'),
      JSON.stringify({
        schema: 'cad-roadmap-step/1',
        units: 'mm',
        toleranceMm: 1e-6,
        relativeVolumeTolerance: 1e-8,
        parts: [
          {
            name: 'Worker source transform',
            file: 'browser-transform.step',
            sha256: createHash('sha256').update(step).digest('hex'),
            expected: {
              volumeMm3: 8000,
              boundsMm: [
                [-5, -10, 0],
                [15, 10, 20],
              ],
            },
          },
        ],
      }),
    )
    if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
    await activate(solid.getByRole('button', { name: '↶', exact: true }))
    const undone = await download('Скачать проект JSON', 'undone.json')
    assert.deepEqual(undone.bodies, before.bodies)
    if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
    await activate(solid.getByRole('button', { name: '↷', exact: true }))
    const redone = await download('Скачать проект JSON', 'redone.json')
    assert.deepEqual(redone.bodies, changed.bodies)
    if (process.argv.includes('--object-history')) {
      async function snapshot(file) {
        const value = await download('Скачать проект JSON', file)
        if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
        return value
      }
      async function historyRoundtrip(before, after, key) {
        await activate(solid.getByRole('button', { name: '↶', exact: true }))
        assert.deepEqual(await snapshot(key + '-undo.json'), before)
        await activate(solid.getByRole('button', { name: '↷', exact: true }))
        assert.deepEqual(await snapshot(key + '-redo.json'), after)
      }
      if (await menu.evaluate(e => e.parentElement.open)) await activate(menu)
      await command('Duplicate')
      const duplicated = await snapshot('duplicated.json')
      assert.equal(duplicated.bodies.length, 3)
      assert.deepEqual(duplicated.bodies.slice(0, 2), redone.bodies)
      const copy = duplicated.bodies[2]
      assert.ok(!redone.bodies.some(b => b.id === copy.id))
      await historyRoundtrip(redone, duplicated, 'duplicate')
      await activate(solid.getByRole('button', { name: copy.name, exact: true }))
      await command('Delete')
      const deleted = await snapshot('deleted-copy.json')
      assert.deepEqual(deleted, redone)
      await historyRoundtrip(duplicated, deleted, 'delete')
      const linked = deleted.bodies.find(b => b.instance),
        source = deleted.bodies.find(b => b.id === linked.instance.sourceId)
      await activate(solid.getByRole('button', { name: linked.name, exact: true }))
      await command('Make independent')
      await solid.getByText('Создаётся независимое тело. Esc — отменить.', { exact: true }).waitFor({ state: 'hidden' })
      const detached = await snapshot('detached.json'),
        body = detached.bodies.find(b => b.id === linked.id)
      assert.equal(body.instance, undefined)
      assert.ok(body.brep)
      assert.deepEqual(
        detached.bodies.find(b => b.id === source.id),
        source,
      )
      const expected = source.brep.vertices.map(v =>
        linked.instance.matrix
          .slice(0, 3)
          .map(row => row[0] * v.point[0] + row[1] * v.point[1] + row[2] * v.point[2] + row[3]),
      )
      for (let axis = 0; axis < 3; axis++)
        for (const fn of [Math.min, Math.max])
          assert.ok(
            Math.abs(fn(...body.brep.vertices.map(v => v.point[axis])) - fn(...expected.map(p => p[axis]))) < 1e-8,
          )
      await historyRoundtrip(deleted, detached, 'detach')
      await solid.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
      await page.reload()
      await solid.getByRole('status', { name: 'history-restore', exact: true }).waitFor({ state: 'hidden' })
      assert.deepEqual(await snapshot('object-reloaded.json'), detached)
    }
    assert.deepEqual(renderErrors, [])
    const gpuActive = await solid.locator('.gpu-layer').evaluate(c => c.style.visibility === 'visible')
    if (process.argv.includes('--require-gpu')) assert.equal(gpuActive, true)
    const report = {
      gpuActive,
      browser: browser.version(),
      placementStep,
      workerRequests: requests,
      applyWithoutNewWorkerRequest: true,
      cancelledLateSuccess: true,
      invalidInput: process.argv.includes('--invalid-input'),
      fieldErrors: process.argv.includes('--field-errors'),
      undoRedo: true,
      objectHistory: process.argv.includes('--object-history'),
      keyboard,
      tabPresses,
      downloads,
    }
    await writeFile(path.join(directory, 'scene-edit-browser.json'), JSON.stringify(report, null, 2) + '\n')
    console.log(report)
  }
} catch (error) {
  if (page) {
    await page.screenshot({ path: path.join(directory, 'failure.png') }).catch(() => {})
    await writeFile(
      path.join(directory, 'failure.txt'),
      await page
        .locator('body')
        .innerText()
        .catch(() => ''),
    )
  }
  throw error
} finally {
  await browser?.close()
  await new Promise(resolve => server.close(resolve))
}
