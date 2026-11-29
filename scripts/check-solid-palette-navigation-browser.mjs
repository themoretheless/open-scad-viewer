import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { readFile, mkdir, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'
const root = path.resolve(process.env.CAD_DIST_DIR ?? 'dist'),
  directory = path.resolve(process.argv[2] ?? '/tmp/solid-palette-navigation')
const theme = process.argv.find(a => a.startsWith('--theme='))?.slice(8) ?? 'system'
assert.ok(['system', 'dark', 'light', 'nord', 'solarized'].includes(theme))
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
let browser, page
const errors = []
try {
  const { playwright } = await loadQualificationPlaywrightPackage()
  const measureGpu = process.argv.includes('--measure-webgpu-orbit')
  if (measureGpu) assert.ok(!process.argv.includes('--verify-svg-isolation'))
  const gpuArgs = measureGpu
    ? [
        '--enable-unsafe-webgpu',
        ...(process.platform === 'darwin' ? ['--use-angle=metal', '--enable-features=WebGPU'] : []),
      ]
    : []
  browser = await playwright.chromium.launch({
    headless: true,
    args: gpuArgs,
    ...(process.env.CHROMIUM_EXECUTABLE ? { executablePath: process.env.CHROMIUM_EXECUTABLE } : {}),
  })
  const context = await browser.newContext({ acceptDownloads: true, viewport: { width: 1440, height: 1100 } })
  const newPage = async () => {
    const tab = await context.newPage()
    tab.on('pageerror', e => {
      errors.push(e.stack ?? String(e))
      console.error(e.stack ?? String(e))
    })
    return tab
  }
  page = await newPage()
  const verifySvg = process.argv.includes('--verify-svg-isolation')
  if (verifySvg) await context.addInitScript(() => Object.defineProperty(navigator, 'gpu', { value: undefined }))
  await page.goto(`http://127.0.0.1:${server.address().port}`)
  function controls(tab) {
    const solid = tab.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
    const topbar = tab.locator('#solid-topbar-slot')
    return { solid, topbar, menu: topbar.locator('summary[title="Файл"]') }
  }
  let { solid, topbar, menu } = controls(page)
  await solid.waitFor()
  async function ready() {
    await solid.getByRole('status', { name: 'history-restore', exact: true }).waitFor({ state: 'hidden' })
    await solid.getByRole('status', { name: 'display-refinement', exact: true }).waitFor({ state: 'hidden' })
  }
  async function closeMenu() {
    if (await menu.evaluate(e => e.parentElement.open)) await menu.click()
  }
  async function exportDoc(file) {
    await ready()
    if (await menu.evaluate(e => !e.parentElement.open)) await menu.click()
    const download = page.waitForEvent('download')
    await topbar.getByRole('button', { name: 'Скачать проект JSON', exact: true }).click()
    await (await download).saveAs(path.join(directory, file))
    await closeMenu()
    return JSON.parse(await readFile(path.join(directory, file), 'utf8'))
  }
  const fixture = {
    version: 1,
    sketches: [],
    bodies: [
      {
        id: 'test-cube',
        name: 'Diagnostic cube',
        mesh: {
          positions: [0, 0, 0, 10, 0, 0, 10, 10, 0, 0, 10, 0, 0, 0, 10, 10, 0, 10, 10, 10, 10, 0, 10, 10],
          indices: [
            0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7,
          ],
        },
      },
    ],
  }
  await ready()
  await menu.click()
  await topbar.locator('input[accept=".json,application/json"]').setInputFiles({
    name: 'diagnostics.json',
    mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify(fixture)),
  })
  await closeMenu()
  await ready()
  await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
  await solid.getByRole('button', { name: 'Diagnostic cube', exact: true }).click()
  const before = await exportDoc('before.json')
  await page.getByRole('button', { name: 'Команды', exact: true }).click()
  const search = page.getByRole('combobox', { name: 'Search commands / Поиск команд' }),
    options = page.getByRole('dialog').getByRole('option')
  await search.waitFor()
  const count = await options.count()
  assert.equal(count, 104)
  const rows = await options.evaluateAll(nodes =>
    nodes.map(n => ({
      id: n.id,
      label: n.querySelector('.command-label')?.textContent,
      disabled: n.getAttribute('aria-disabled') === 'true',
      reason: n.querySelector('.command-disabled-reason')?.textContent,
      describedBy: n.getAttribute('aria-describedby'),
    })),
  )
  assert.equal(new Set(rows.map(r => r.id)).size, count)
  for (const row of rows) {
    assert.ok(row.label?.trim())
    if (row.disabled) {
      assert.ok(row.reason?.trim())
      assert.ok(row.describedBy)
      assert.equal(await page.locator('[id=' + JSON.stringify(row.describedBy) + ']').textContent(), row.reason)
    }
  }
  for (let i = 0; i < count; i++) {
    await options.nth(i).hover()
    assert.equal(await options.nth(i).getAttribute('aria-selected'), 'true')
  }
  await search.press('Escape')
  await search.waitFor({ state: 'hidden' })
  // The application shortcut opens the application palette. Reopen the same
  // Solid palette before qualifying its keyboard navigation.
  await page.getByRole('button', { name: 'Команды', exact: true }).click()
  await search.waitFor()
  assert.equal(await options.count(), count)
  await search.press('ArrowDown')
  const enabled = new Set(await options.evaluateAll(nodes => nodes.map(n => n.id))),
    visited = new Set()
  for (let i = 0; i < enabled.size; i++) {
    const id = await search.getAttribute('aria-activedescendant')
    assert.ok(enabled.has(id), 'Active ' + id + ' must be one of ' + [...enabled].join(','))
    assert.ok(!visited.has(id))
    visited.add(id)
    assert.equal(await search.evaluate(e => e === document.activeElement), true)
    if ((await page.locator('[id=' + JSON.stringify(id) + ']').getAttribute('aria-disabled')) === 'true') {
      await search.press('Enter')
      assert.equal(await search.isVisible(), true)
    }
    await search.press('ArrowDown')
  }
  assert.deepEqual(visited, enabled)
  assert.equal(visited.size, count)
  await page.screenshot({ path: path.join(directory, 'palette.png') })
  await search.press('Escape')
  assert.deepEqual(await exportDoc('after.json'), before)
  const primitiveCases = []
  async function execute(label, method, measureKeyboardLatency = false) {
    const launcher = page.getByRole('button', { name: 'Команды', exact: true })
    if (method === 'keyboard') {
      await launcher.focus()
      await page.keyboard.press('Enter')
    } else await launcher.click()
    await search.fill(label)
    // Locate by the visible title only: descriptions and shortcuts also contribute to the accessible name.
    const row = options.filter({ has: page.getByText(label, { exact: true }) }).first()
    if (method === 'mouse') await row.click()
    else {
      const id = await row.getAttribute('id')
      for (let n = 0; n < (await options.count()) && (await search.getAttribute('aria-activedescendant')) !== id; n++)
        await search.press('ArrowDown')
      assert.equal(await search.getAttribute('aria-activedescendant'), id)
      if (measureKeyboardLatency)
        await search.evaluate(node => {
          node.addEventListener(
            'keydown',
            () => {
              window.editKeydownTime = performance.now()
            },
            { capture: true, once: true },
          )
        })
      await search.press('Enter')
    }
    await search.waitFor({ state: 'hidden' })
    await solid.getByRole('status', { name: 'primitive-build', exact: true }).waitFor({ state: 'hidden' })
    await ready()
  }
  if (process.argv.includes('--primitives')) {
    for (const [index, label] of [
      'Куб',
      'Клин',
      'Цилиндр',
      'Усечённый конус',
      'Труба',
      'Конус',
      'Сфера',
      'Тор',
    ].entries()) {
      for (const method of ['mouse', 'keyboard']) {
        const prefix = 'primitive-' + index + '-' + method
        await execute(label, method)
        const added = await exportDoc(prefix + '.json')
        assert.equal(added.bodies.length, before.bodies.length + 1)
        assert.deepEqual(added.bodies.slice(0, -1), before.bodies)
        const body = added.bodies.at(-1)
        assert.ok(body.mesh.indices.length > 0 && body.mesh.positions.length > 0)
        assert.ok(body.name.includes(label), body.name)
        await execute('Отменить', method)
        assert.deepEqual(await exportDoc(prefix + '-undo.json'), before)
        await execute('Повторить', method)
        assert.deepEqual(await exportDoc(prefix + '-redo.json'), added)
        await execute('Отменить', method)
        primitiveCases.push({ label, method, bodyName: body.name, undoExact: true, redoExact: true })
      }
    }
  }
  const editingCases = []
  if (process.argv.includes('--body-edits')) {
    for (const method of ['mouse', 'keyboard']) {
      const original = solid.getByRole('button', { name: 'Diagnostic cube', exact: true })
      if (method === 'mouse') await original.click()
      else {
        await original.focus()
        await page.keyboard.press('Enter')
      }
      await execute('Копия', method)
      const copy = await exportDoc('duplicate-' + method + '.json')
      assert.equal(copy.bodies.length, 2)
      const duplicate = copy.bodies.find(b => b.id !== before.bodies[0].id)
      assert.ok(duplicate?.id)
      assert.deepEqual(
        copy.bodies.find(b => b.id === before.bodies[0].id),
        before.bodies[0],
      )
      const item = solid.getByRole('button', { name: duplicate.name, exact: true })
      if (method === 'mouse') await item.click()
      else {
        await item.focus()
        await page.keyboard.press('Enter')
      }
      await execute('Удалить', method)
      assert.deepEqual(await exportDoc('delete-' + method + '.json'), before)
      await execute('Отменить', method)
      assert.deepEqual(await exportDoc('restore-copy-' + method + '.json'), copy)
      await execute('Повторить', method)
      assert.deepEqual(await exportDoc('repeat-delete-' + method + '.json'), before)
      editingCases.push({
        method,
        sourceId: before.bodies[0].id,
        copyId: duplicate.id,
        undoExact: true,
        redoExact: true,
      })
    }
  }
  let instanceCase
  if (process.argv.includes('--instance-delete')) {
    const select = name => solid.getByRole('button', { name, exact: true }).click()
    const source = before.bodies[0]
    await select(source.name)
    await execute('Создать связанный экземпляр', 'keyboard')
    await solid.getByRole('button', { name: 'Готово · Enter', exact: true }).click()
    const linked = await exportDoc('linked.json')
    const copy = linked.bodies.find(body => body.instance?.sourceId === source.id)
    assert.ok(copy)
    await select(source.name)
    await execute('Удалить', 'mouse')
    await page
      .getByText(/Нельзя удалить источник/)
      .first()
      .waitFor()
    assert.deepEqual(await exportDoc('refused.json'), linked)
    await select(copy.name)
    await execute('Сделать независимым', 'keyboard')
    const detached = await exportDoc('detached.json')
    const independent = detached.bodies.find(body => body.id === copy.id)
    assert.ok(independent && !independent.instance)
    assert.ok(independent.mesh.positions.length > 0)
    await select(source.name)
    await execute('Удалить', 'mouse')
    const deleted = await exportDoc('source-deleted.json')
    assert.deepEqual(deleted.bodies, [independent])
    await execute('Отменить', 'keyboard')
    assert.deepEqual(await exportDoc('undo-source-delete.json'), detached)
    await execute('Отменить', 'keyboard')
    assert.deepEqual(await exportDoc('undo-detach.json'), linked)
    await execute('Повторить', 'keyboard')
    await execute('Повторить', 'keyboard')
    assert.deepEqual(await exportDoc('redo-source-delete.json'), deleted)
    await topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
    await page.reload()
    assert.deepEqual(await exportDoc('reloaded-source-delete.json'), deleted)
    instanceCase = {
      sourceId: source.id,
      copyId: copy.id,
      linkedDeletionRefused: true,
      detachedBodyPreserved: true,
      historyExact: true,
      reloadExact: true,
    }
  }
  let largeInstanceCase
  if (process.argv.includes('--large-instance-delete')) {
    const source = before.bodies[0]
    const instances = Array.from({ length: 1000 }, (_, i) => ({
      id: 'linked-' + i,
      name: 'Linked ' + i,
      instance: {
        sourceId: source.id,
        matrix: [
          [1, 0, 0, (i % 40) * 12],
          [0, 1, 0, Math.floor(i / 40) * 12],
          [0, 0, 1, 0],
          [0, 0, 0, 1],
        ],
      },
    }))
    const scene = { ...before, bodies: [source, ...instances] }
    await menu.click()
    await topbar.locator('input[accept=".json,application/json"]').setInputFiles({
      name: 'large-linked.json',
      mimeType: 'application/json',
      buffer: Buffer.from(JSON.stringify(scene)),
    })
    await closeMenu()
    await ready()
    const loaded = await exportDoc('loaded-1000.json')
    assert.deepEqual(loaded, scene)
    let orbit
    if (measureGpu || process.argv.includes('--measure-svg-orbit')) {
      assert.ok(verifySvg || measureGpu)
      const viewport = solid.locator('svg[aria-label="Холст тел 3D"]')
      const polygon = viewport.locator('polygon[data-body]').first()
      const canvas = solid.locator('canvas.gpu-layer')
      if (measureGpu) await canvas.waitFor({ state: 'visible' })
      const initialView = measureGpu ? await canvas.screenshot() : await polygon.getAttribute('points')
      const box = await viewport.boundingBox()
      const x = box.x + box.width / 2,
        y = box.y + box.height / 2
      await page.mouse.move(x, y)
      await page.mouse.down({ button: 'right' })
      await page.evaluate(() => {
        window.orbitTimes = []
        const tick = t => {
          window.orbitTimes.push(t)
          window.orbitFrame = requestAnimationFrame(tick)
        }
        window.orbitFrame = requestAnimationFrame(tick)
      })
      await page.mouse.move(x + 100, y + 40, { steps: 48 })
      await page.mouse.up({ button: 'right' })
      const times = await page.evaluate(() => {
        cancelAnimationFrame(window.orbitFrame)
        return window.orbitTimes
      })
      if (measureGpu) assert.ok(!(await canvas.screenshot()).equals(initialView), 'GPU view must change during orbit')
      else assert.notEqual(await polygon.getAttribute('points'), initialView)
      assert.ok(times.length >= 3)
      const intervals = times
        .slice(1)
        .map((t, i) => t - times[i])
        .sort((a, b) => a - b)
      const elapsed = times.at(-1) - times[0]
      const cdp = await page.context().newCDPSession(page)
      const heap = await cdp.send('Runtime.getHeapUsage')
      await cdp.detach()
      await page.reload()
      await ready()
      orbit = {
        renderer: measureGpu ? 'WebGPU' : 'SVG',
        inputSteps: 48,
        viewportPx: [box.width, box.height],
        elapsedMs: elapsed,
        animationFrameIntervals: intervals.length,
        meanAnimationFps: (1000 * intervals.length) / elapsed,
        p95IntervalMs: intervals[Math.ceil(intervals.length * 0.95) - 1],
        jsHeapUsedBytes: heap.usedSize,
      }
    }
    await solid.getByRole('button', { name: source.name, exact: true }).click()
    await page.getByRole('button', { name: 'Команды', exact: true }).click()
    await search.fill('Удалить')
    const row = options.filter({ has: page.getByText('Удалить', { exact: true }) }).first()
    await row.evaluate(node => {
      node.addEventListener(
        'click',
        () => {
          const started = performance.now()
          window.deletionRefusalLatency = new Promise(resolve => {
            const observer = new MutationObserver(() => {
              if (!document.querySelector('.error-bar')?.textContent.includes('1000')) return
              observer.disconnect()
              resolve(performance.now() - started)
            })
            observer.observe(document.body, { subtree: true, childList: true, characterData: true })
          })
        },
        { capture: true, once: true },
      )
    })
    await row.click()
    await page
      .getByText(/Нельзя удалить источник.*1000/)
      .first()
      .waitFor()
    const latencyMs = await page.evaluate(() => window.deletionRefusalLatency)
    assert.ok(Number.isFinite(latencyMs))
    assert.deepEqual(await exportDoc('refused-1000.json'), scene)
    await topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
    await page.reload()
    assert.deepEqual(await exportDoc('reloaded-1000.json'), scene)
    const chosen = instances[41]
    await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
    const target = solid.getByRole('button', { name: chosen.name, exact: true })
    const list = solid.locator('.scene-list')
    for (let step = 0; step < 20 && !(await target.count()); step++) {
      await list.hover()
      await page.mouse.wheel(0, 300)
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
    }
    await target.click()
    const isolate = solid.getByRole('button', { name: 'Изолировать тела', exact: true })
    const drawnIds = async () =>
      solid
        .locator('svg polygon[data-body]')
        .evaluateAll(nodes =>
          [
            ...new Set(
              nodes
                .filter(node => getComputedStyle(node).display !== 'none' && node.points.numberOfItems >= 3)
                .map(node => node.getAttribute('data-body')),
            ),
          ].sort(),
        )
    const allIds = scene.bodies.map(body => body.id).sort()
    if (verifySvg) assert.deepEqual(await drawnIds(), allIds)
    const neighbor = instances[42]
    await solid.getByRole('button', { name: neighbor.name, exact: true }).click({ modifiers: ['Shift'] })
    const pair = [chosen.id, neighbor.id]
    await isolate.click()
    const preferences = () => page.evaluate(() => JSON.parse(localStorage.getItem('scad-solid-workspace-v1')))
    const finishIsolation = solid.getByRole('button', { name: 'Выйти из изоляции', exact: true })
    assert.equal(await finishIsolation.getAttribute('aria-pressed'), 'true')
    assert.deepEqual((await preferences()).isolated, [pair])
    if (verifySvg) assert.deepEqual(await drawnIds(), [...pair].sort())
    await target.click()
    await solid.getByRole('button', { name: 'Изолировать внутри', exact: true }).click()
    assert.deepEqual((await preferences()).isolated, [pair, [chosen.id]])
    if (verifySvg) assert.deepEqual(await drawnIds(), [chosen.id])
    assert.deepEqual(await exportDoc('isolated-1000.json'), scene)
    await page.reload()
    await ready()
    await finishIsolation.waitFor()
    assert.deepEqual((await preferences()).isolated, [pair, [chosen.id]])
    if (verifySvg) assert.deepEqual(await drawnIds(), [chosen.id])
    await finishIsolation.focus()
    await finishIsolation.press('Enter')
    assert.deepEqual((await preferences()).isolated, [pair])
    if (verifySvg) assert.deepEqual(await drawnIds(), [...pair].sort())
    await finishIsolation.focus()
    await finishIsolation.press('Enter')
    await isolate.waitFor()
    assert.deepEqual((await preferences()).isolated, [])
    if (verifySvg) assert.deepEqual(await drawnIds(), allIds)
    assert.deepEqual(await exportDoc('unisolated-1000.json'), scene)
    await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
    for (let step = 0; step < 20 && !(await target.count()); step++) {
      await list.hover()
      await page.mouse.wheel(0, 300)
      await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
    }
    await target.click()
    const keydownToReadyMs = {}
    async function measureEdit(label) {
      await execute(label, 'keyboard', true)
      const elapsed = await page.evaluate(() => performance.now() - window.editKeydownTime)
      assert.ok(Number.isFinite(elapsed) && elapsed > 0)
      keydownToReadyMs[label] = elapsed
    }
    await measureEdit('Сделать независимым')
    await solid.getByRole('button', { name: 'Сделать независимым', exact: true }).waitFor({ state: 'hidden' })
    const detached = await exportDoc('detached-1000.json')
    assert.deepEqual(
      detached.bodies.filter(body => body.id !== chosen.id),
      scene.bodies.filter(body => body.id !== chosen.id),
    )
    const body = detached.bodies.find(body => body.id === chosen.id)
    assert.ok(body && !body.instance)
    assert.deepEqual(body.mesh.indices, source.mesh.indices)
    assert.deepEqual(
      body.mesh.positions,
      source.mesh.positions.map((value, i) => value + chosen.instance.matrix[i % 3][3]),
    )
    await measureEdit('Отменить')
    assert.deepEqual(await exportDoc('undo-detach-1000.json'), scene)
    await measureEdit('Повторить')
    assert.deepEqual(await exportDoc('redo-detach-1000.json'), detached)
    await topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
    const crashRecovery = process.argv.includes('--crash-after-detach')
    if (crashRecovery) {
      const url = page.url()
      const session = await context.newCDPSession(page)
      const crashed = page.waitForEvent('crash')
      void session.send('Page.crash').catch(() => {})
      await crashed
      await page.close()
      page = await newPage()
      ;({ solid, topbar, menu } = controls(page))
      await page.goto(url)
      await topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
      assert.deepEqual(await exportDoc('crash-recovered-detach-1000.json'), detached)
    }
    await page.reload()
    assert.deepEqual(await exportDoc('reloaded-detach-1000.json'), detached)
    let concurrentRecovery
    if (process.argv.includes('--concurrent-recovery')) {
      const url = page.url()
      const rival = await newPage()
      await rival.goto(url)
      const saved = tab =>
        controls(tab).topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
      await saved(rival)
      const variant = name => ({
        ...detached,
        bodies: detached.bodies.map(b => (b.id === source.id ? { ...b, name } : b)),
      })
      async function importVariant(tab, doc) {
        const { menu, topbar } = controls(tab)
        if (!(await menu.evaluate(e => e.parentElement.open))) await menu.click()
        await topbar.locator('input[accept=".json,application/json"]').setInputFiles({
          name: 'edit.json',
          mimeType: 'application/json',
          buffer: Buffer.from(JSON.stringify(doc)),
        })
      }
      const first = variant('Source edit A'),
        second = variant('Source edit B')
      const queued = process.argv.includes('--queue-writers')
      if (queued) {
        const lock = await page.evaluate(() => {
          const key = ['scad-main-modeler-v1', 'scad-solid-modeler-v1'].find(k => localStorage.getItem(k))
          if (!key) throw Error('Missing saved draft')
          const name = 'solid-draft:' + key
          window.writerGate = navigator.locks.request(
            name,
            () =>
              new Promise(resolve => {
                window.releaseWriterGate = resolve
              }),
          )
          return name
        })
        await page.waitForFunction(() => typeof window.releaseWriterGate === 'function')
        const waitPending = count =>
          page.waitForFunction(
            async ({ lock, count }) => {
              const { pending } = await navigator.locks.query()
              return new Set(pending.filter(item => item.name === lock).map(item => item.clientId)).size === count
            },
            { lock, count },
          )
        try {
          await importVariant(page, first)
          await waitPending(1)
          await importVariant(rival, second)
          await waitPending(2)
        } finally {
          await page.evaluate(() => {
            window.releaseWriterGate()
            return window.writerGate
          })
        }
      } else {
        await importVariant(page, first)
        await saved(page)
        await importVariant(rival, second)
      }
      await saved(page)
      assert.deepEqual(await exportDoc('winner-1000.json'), first)
      await rival
        .getByText(/Документ изменён в другой вкладке/)
        .first()
        .waitFor()
      const original = page
      page = rival
      ;({ solid, topbar, menu } = controls(page))
      assert.deepEqual(await exportDoc('conflicting-local-1000.json'), second)
      await rival.close()
      page = original
      ;({ solid, topbar, menu } = controls(page))
      await page.reload()
      await saved(page)
      assert.deepEqual(await exportDoc('winner-recovered-1000.json'), first)
      for (const phase of ['before', 'after']) {
        const session = await context.newCDPSession(page)
        await session.send('Debugger.enable')
        await page.evaluate(phase => {
          const put = IDBObjectStore.prototype.put
          IDBObjectStore.prototype.put = function (...args) {
            if (this.name === 'heads') {
              /* eslint-disable no-debugger -- debugger pauses the page through CDP at the chosen IndexedDB write */
              if (phase === 'before') debugger
              else
                this.transaction.addEventListener(
                  'complete',
                  () => {
                    debugger
                  },
                  { once: true },
                )
              /* eslint-enable no-debugger */
            }
            return put.apply(this, args)
          }
        }, phase)
        const paused = new Promise(resolve => session.once('Debugger.paused', resolve))
        await importVariant(page, second)
        await paused
        const crashed = page.waitForEvent('crash')
        void session.send('Page.crash').catch(() => {})
        await crashed
        await page.close()
        page = await newPage()
        ;({ solid, topbar, menu } = controls(page))
        await page.goto(url)
        await saved(page)
        assert.deepEqual(await exportDoc('crash-' + phase + '-write-1000.json'), phase === 'before' ? first : second)
      }
      concurrentRecovery = {
        twoDistinctWaitingWriters: queued,
        staleWriterPreservedLocally: true,
        publishedDocumentExact: true,
        crashBeforeHeadWriteExact: true,
        crashAfterHeadCommitExact: true,
      }
    }
    largeInstanceCase = {
      concurrentRecovery,
      crashAfterSavedDetachVerified: crashRecovery,
      keydownToReadyMs,
      orbit,
      ...(verifySvg
        ? { svgBodiesBefore: allIds.length, svgIsolatedBody: chosen.id, svgBodiesRestored: allIds.length }
        : {}),
      isolationLevels: [pair, [chosen.id]],
      keyboardExitLevels: 2,
      isolationReloadExact: true,
      isolationExitPreservedDocument: true,
      detachedId: chosen.id,
      remainingLinked: detached.bodies.filter(body => body.instance).length,
      detachedPlacementExact: true,
      detachHistoryExact: true,
      detachedReloadExact: true,
      instances: instances.length,
      refusedSource: source.id,
      clickToErrorDomMs: latencyMs,
      documentExactlyPreserved: true,
      reloadExact: true,
    }
  }
  assert.deepEqual(errors, [])
  const report = {
    browser: browser.version(),
    scope: largeInstanceCase
      ? 'source deletion refusal and reload with 1000 linked instances'
      : instanceCase
        ? 'instance source deletion, detachment, history and reload'
        : primitiveCases.length
          ? 'palette navigation and eight primitive commands with undo/redo'
          : editingCases.length
            ? 'palette navigation, duplicate and delete with undo/redo'
            : 'palette navigation',
    options: count,
    pointerVisited: count,
    keyboardVisited: visited.size,
    disabledExplained: rows.filter(r => r.disabled).length,
    documentUnchanged: !instanceCase && !largeInstanceCase,
    navigationDocumentUnchanged: true,
    primitiveCases,
    editingCases,
    instanceCase,
    largeInstanceCase,
    rows,
  }
  await writeFile(path.join(directory, 'palette-navigation.json'), JSON.stringify(report, null, 2))
  console.log(report)
} catch (error) {
  console.error('Page errors:', errors)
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
