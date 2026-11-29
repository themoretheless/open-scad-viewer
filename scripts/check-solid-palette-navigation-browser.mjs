import { verifyLargeInstance } from './solid-palette-large-instance-browser.mjs'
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
    largeInstanceCase = await verifyLargeInstance({
      page,
      solid,
      topbar,
      menu,
      before,
      ready,
      closeMenu,
      exportDoc,
      measureGpu,
      verifySvg,
      search,
      options,
      execute,
      context,
      newPage,
      controls,
      selectPage(tab) {
        page = tab
        const handles = controls(tab)
        ;({ solid, topbar, menu } = handles)
        return handles
      },
    })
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
