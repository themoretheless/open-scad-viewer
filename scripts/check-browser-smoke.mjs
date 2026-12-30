// Browser smoke gate (roadmap P5): boots the built app in headless Chromium
// with the no-GPU render seam (?renderSeam=recording) and runs the main UI
// flows with operation-count budgets.
//
//   node scripts/check-browser-smoke.mjs [outputDir] [--update-baseline]
//
// Requires `vite build` output in dist/ (or SMOKE_DIST) and the qualification
// Playwright package (tools/browser-qualification).
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { appendFile, mkdir, readFile, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { twoTabConflict } from './browserSmokeTwoTabs.mjs'
import { viewerCommandEffects } from './browserSmokeViewerCommands.mjs'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'
import { auditOpenedSurfaces, axeViolations } from './browserSmokeAccessibility.mjs'
import { solidCommandMatrix } from './browserSmokeCommandMatrix.mjs'
import { runControlModels } from './browserSmokeControlModels.mjs'
import { dimensionFieldKeys } from './browserSmokeDimensionEnter.mjs'
import { solidActionLatency, timingTable } from './browserSmokeLatency.mjs'
import { buildRecovery } from './browserSmokeBuildRecovery.mjs'
import { everyChunkLoadsFirst } from './browserSmokeChunks.mjs'
import { refusedChamferMarksItsEdge } from './browserSmokeRefusedEdge.mjs'
import { bracketTransition } from './browserSmokeBracketTransition.mjs'
import { linkedArrayEditing } from './browserSmokeLinkedArray.mjs'
import { printJobForMachine } from './browserSmokePrintJob.mjs'
import { projectBuildsAndPersists } from './browserSmokeProject.mjs'
import { dragTiltedGizmo } from './browserSmokeTiltedGizmo.mjs'
import { runSolidEditScenario } from './browserSmokeRunSolidEditScenario.mjs'
import { checkWorkbenchAndViewport } from './browserSmokeCheckWorkbenchAndViewport.mjs'
import { checkSolidPersistenceAndFillet } from './browserSmokeCheckSolidPersistenceAndFillet.mjs'

const root = path.resolve(process.env.SMOKE_DIST ?? 'dist')
const directory = path.resolve(process.argv.slice(2).find(arg => !arg.startsWith('--')) ?? 'tmp/browser-smoke')
const updateBaseline = process.argv.includes('--update-baseline')
// axe-core (devDependency) is injected into the page only by this smoke run, never bundled.
const AXE_SCRIPT = path.resolve('node_modules/axe-core/axe.min.js')
const AXE_ROUTE = '/__smoke/axe.min.js'
// Budgets for one Apply of each command, measured with the recording seam.
const BUDGET = {
  historyCommitsPerApply: 1,
  maxSolidWorkerRequestsPerApply: 12,
  maxDocumentClonesPerApply: 12,
  maxGeometryWorkerRequestsPerExampleBuild: 4,
}

const CONTENT_TYPES = {
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.wasm': 'application/wasm',
  '.json': 'application/json',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
}
await mkdir(directory, { recursive: true })
const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost')
    // No local MCP editor bridge runs here: answer its poll without the bridge header so the
    // app stops polling, as a plain static host would without logging a failed request.
    if (url.pathname === '/favicon.ico' || url.pathname === '/__openscada/mcp-editor') {
      res.writeHead(204).end()
      return
    }
    // Same-origin route for axe-core so the app's CSP ('script-src self') admits it.
    if (url.pathname === AXE_ROUTE) {
      res.setHeader('Content-Type', 'text/javascript')
      res.end(await readFile(AXE_SCRIPT))
      return
    }
    const file = path.resolve(root, '.' + (url.pathname === '/' ? '/index.html' : decodeURIComponent(url.pathname)))
    if (!file.startsWith(root + path.sep)) {
      res.writeHead(403).end()
      return
    }
    res.setHeader('Content-Type', CONTENT_TYPES[path.extname(file)] ?? 'application/octet-stream')
    res.end(await readFile(file))
  } catch {
    res.writeHead(404).end()
  }
})
await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))

const errors = []
const steps = []
const budgets = {}
let browser, page
let current = 'start'
async function step(name, run) {
  const started = Date.now()
  current = name
  console.log('step', name)
  await run()
  steps.push({ name, ms: Date.now() - started })
}

try {
  const { playwright } = await loadQualificationPlaywrightPackage()
  browser = await playwright.chromium.launch({
    headless: true,
    ...(process.env.CHROMIUM_EXECUTABLE ? { executablePath: process.env.CHROMIUM_EXECUTABLE } : {}),
  })
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    colorScheme: 'light',
    reducedMotion: 'reduce',
    locale: 'ru-RU',
  })
  page = await context.newPage()
  page.on('pageerror', error => {
    errors.push(`pageerror: ${error.stack ?? error}`)
    console.error(error)
  })
  page.on('console', message => {
    if (message.type() === 'error') {
      errors.push(`console: ${message.text()}`)
      console.error(message.text())
    }
  })

  const operations = () => page.evaluate(() => window.__osvTest.operations())
  const viewport = () => page.evaluate(() => window.__osvTest.viewport())
  const delta = (after, before) => Object.fromEntries(Object.keys(after).map(key => [key, after[key] - before[key]]))
  // Solid workspace helpers for one page (the C3 scenario runs in its own fresh context).
  function solidUi(target) {
    const region = target.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
    const palette = target.getByRole('combobox', { name: 'Search commands / Поиск команд' })
    return {
      solid: region,
      search: palette,
      async ready() {
        await target.waitForFunction(() => !document.body.innerText.includes('Восстанавливаю геометрию'))
        for (const name of ['history-restore', 'primitive-build', 'display-refinement']) {
          await region.getByRole('status', { name, exact: true }).waitFor({ state: 'hidden' })
        }
      },
      async command(name) {
        await target.getByRole('button', { name: 'Команды ⌘K', exact: true }).click()
        await palette.fill(name)
        await palette.press('Enter')
        await palette.waitFor({ state: 'detached' })
      },
      async input(name, value) {
        await region.getByRole('textbox', { name, exact: true }).fill(value)
      },
    }
  }
  const { solid, search, ready, command, input } = solidUi(page)
  const bodies = () => solid.locator('[data-body]').count()
  // User-path commits land asynchronously (commitInWorker after the worker validates);
  // wait for the history counter to move past `before` instead of reading it early.
  const commitLanded = before =>
    page.waitForFunction(n => window.__osvTest.operations().historyCommits > n, before.historyCommits, {
      timeout: 30000,
    })
  async function expectFocus(locator) {
    await page.waitForFunction(element => element === document.activeElement, await locator.elementHandle(), {
      timeout: 5000,
    })
  }
  async function openAndCloseModal(opener, open) {
    await open()
    const dialog = page.getByRole('dialog').last()
    await dialog.waitFor({ state: 'visible' })
    assert.equal(await dialog.getAttribute('aria-modal'), 'true')
    assert.ok(await dialog.evaluate(element => element.contains(document.activeElement)), 'focus moves into the modal')
    await page.keyboard.press('Escape')
    await dialog.waitFor({ state: 'detached' })
    if (opener) await expectFocus(opener)
    // Without an opener (menu items close with their menu) only closing is asserted.
  }
  async function openShortcuts() {
    await page.locator('details.settings-menu > summary').click()
    await page.locator('details[open] button', { hasText: 'Горячие клавиши' }).first().click()
  }

  await step('open app with the recording render seam', async () => {
    await page.goto(`http://127.0.0.1:${server.address().port}/?renderSeam=recording`)
    await solid.waitFor({ timeout: 20000 })
    assert.equal(await page.evaluate(() => window.__osvTest?.renderSeam), 'recording')
    await ready()
  })

  await step('every chunk of the build loads on its own', () =>
    everyChunkLoadsFirst(browser, root, `http://127.0.0.1:${server.address().port}`),
  )

  await step('main window passes the accessibility audit', async () => {
    assert.deepEqual(await page.evaluate(() => window.__osvTest.accessibility()), [])
  })

  await step('main window passes the axe-core WCAG 2.1 A/AA audit', async () => {
    await page.addScriptTag({ url: AXE_ROUTE })
    const violations = await axeViolations(page)
    assert.deepEqual(violations, [], `axe-core violations:\n${JSON.stringify(violations, null, 2)}`)
  })

  await step('command palette opens, cancels and restores focus', async () => {
    const trigger = page.getByRole('button', { name: 'Команды ⌘K', exact: true })
    await trigger.focus()
    await page.keyboard.press('Enter')
    await expectFocus(search)
    await page.keyboard.insertText('not-a-command')
    await page.keyboard.press('Escape')
    await search.waitFor({ state: 'detached' })
    await expectFocus(trigger)
  })

  await step('rectangle with exact input is one history commit', async () => {
    const before = await operations()
    await command('Rectangle')
    await input('Начальная координата X', '0 mm')
    await input('Начальная координата Y', '0 mm')
    await input('Размер прямоугольника Ширина', '10 mm')
    await input('Размер прямоугольника Высота', '6 mm')
    await solid.getByRole('button', { name: 'Создать прямоугольник', exact: true }).click()
    await ready()
    await commitLanded(before)
    const used = delta(await operations(), before)
    budgets.rectangle = used
    assert.equal(used.historyCommits, BUDGET.historyCommitsPerApply, 'one rectangle = one history commit')
    // The created sketch stays selected; Escape closes the numeric panel.
    await page.keyboard.press('Escape')
  })

  let bodiesAfterExtrude
  await step('extrude with exact height and Apply', async () => {
    const bodiesBefore = await bodies()
    const before = await operations()
    await command('Extrude')
    await solid.getByText('Новое', { exact: true }).click()
    await solid.getByLabel('Высота, мм', { exact: true }).fill('7 mm')
    await solid.getByRole('button', { name: 'Готово · Enter', exact: true }).click()
    await ready()
    await page.waitForFunction(
      count => document.querySelectorAll('[aria-label="Solid — CAD-лепка"] [data-body]').length > count,
      bodiesBefore,
    )
    bodiesAfterExtrude = await bodies()
    await commitLanded(before)
    const used = delta(await operations(), before)
    budgets.extrude = used
    assert.equal(used.historyCommits, BUDGET.historyCommitsPerApply, 'one Apply = one history commit')
    assert.ok(
      used.solidWorkerRequests >= 1 && used.solidWorkerRequests <= BUDGET.maxSolidWorkerRequestsPerApply,
      `extrude worker requests ${used.solidWorkerRequests}`,
    )
    assert.ok(used.documentClones <= BUDGET.maxDocumentClonesPerApply, `extrude document clones ${used.documentClones}`)
    // Large results are walked in full, so a second walk of the same answer is a regression.
    assert.ok(used.solidResultChecks >= 1, 'worker answers are checked')
    assert.ok(
      used.solidResultChecks <= used.solidWorkerRequests,
      `${used.solidResultChecks} checks of ${used.solidWorkerRequests} answers`,
    )
  })

  await step('undo and redo restore the extrude without new commits', async () => {
    const before = await operations()
    await page.locator('#solid-topbar-slot').getByRole('button', { name: 'Отменить · Ctrl/⌘ Z', exact: true }).click()
    await ready()
    await page.waitForFunction(
      count => document.querySelectorAll('[aria-label="Solid — CAD-лепка"] [data-body]').length < count,
      bodiesAfterExtrude,
    )
    await page
      .locator('#solid-topbar-slot')
      .getByRole('button', { name: 'Повторить · Ctrl/⌘ Shift Z', exact: true })
      .click()
    await ready()
    await page.waitForFunction(
      count => document.querySelectorAll('[aria-label="Solid — CAD-лепка"] [data-body]').length === count,
      bodiesAfterExtrude,
    )
    const used = delta(await operations(), before)
    budgets.undoRedo = used
    assert.equal(used.historyCommits, 0, 'undo/redo never commit')
    assert.equal(used.historyRestores, 2, 'one restore per undo and per redo')
  })

  async function rectangle(width, height) {
    const before = await operations()
    await command('Rectangle')
    await input('Начальная координата X', '0 mm')
    await input('Начальная координата Y', '0 mm')
    await input('Размер прямоугольника Ширина', `${width} mm`)
    await input('Размер прямоугольника Высота', `${height} mm`)
    await solid.getByRole('button', { name: 'Создать прямоугольник', exact: true }).click()
    await ready()
    await commitLanded(before)
    await page.keyboard.press('Escape')
  }
  async function waitBodies(predicate, arg) {
    await page.waitForFunction(
      // No `new Function`: the page CSP forbids string evaluation.
      ([source, value]) => {
        const count = document.querySelectorAll('[aria-label="Solid — CAD-лепка"] [data-body]').length
        return source === 'count > value' ? count > value : count === value
      },
      [predicate, arg],
    )
  }

  // C4 in the browser: a refused parameter is explained in place, marks its field and
  // input object `invalid`, blocks Apply and leaves the document unchanged.
  await step('extrude with zero height is refused in place with a localized reason', async () => {
    await rectangle(10, 6)
    const bodiesBefore = await bodies()
    const before = await operations()
    await command('Extrude')
    await solid.getByText('Новое', { exact: true }).click()
    const heightField = solid.getByLabel('Высота, мм', { exact: true })
    await heightField.fill('0 mm')
    await solid.getByText('Высота выдавливания должна быть ненулевой.', { exact: false }).first().waitFor()
    await page.waitForFunction(() =>
      document.querySelector('[data-field="height"][aria-invalid="true"], [data-field="height"] [aria-invalid="true"]'),
    )
    const overlay = solid.locator('g.invalid-input-geometry')
    await overlay.waitFor({ state: 'attached' })
    const invalidIds = (await overlay.getAttribute('data-invalid-ids')).split(' ').filter(Boolean)
    assert.ok(invalidIds.length >= 1, 'the failed input object is outlined in the 3D view')
    assert.ok(await overlay.locator('path, polygon').count(), 'the invalid outline has geometry')
    assert.equal(
      await solid.getByRole('button', { name: 'Готово · Enter', exact: true }).isDisabled(),
      true,
      'Apply is blocked',
    )
    assert.equal(await bodies(), bodiesBefore, 'the refused preview adds no body')
    // Correcting the value clears the mark and Apply commits once.
    await heightField.fill('3 mm')
    await overlay.waitFor({ state: 'detached' })
    assert.equal(await page.locator('[data-field="height"][aria-invalid="true"]').count(), 0)
    await solid.getByRole('button', { name: 'Готово · Enter', exact: true }).click()
    await ready()
    await waitBodies('count > value', bodiesBefore)
    await commitLanded(before)
    const used = delta(await operations(), before)
    budgets.refusedThenCorrected = used
    assert.equal(
      used.historyCommits,
      BUDGET.historyCommitsPerApply,
      'the refusal commits nothing; the correction commits once',
    )
  })

  await checkSolidPersistenceAndFillet({
    step,
    bodies,
    solid,
    waitBodies,
    page,
    ready,
    directory,
    budgets,
    command,
    operations,
    commitLanded,
    delta,
    BUDGET,
  })

  await checkWorkbenchAndViewport({
    step,
    page,
    budgets,
    directory,
    openAndCloseModal,
    openShortcuts,
    updateBaseline,
    operations,
    viewport,
    delta,
    BUDGET,
    expectFocus,
  })

  await runSolidEditScenario({
    step,
    browser,
    errors,
    solidUi,
    server,
    directory,
    budgets,
  })

  // The remaining nine C3 control models, each in a fresh context (scripts/browserSmokeControlModels.mjs).
  await step('control models through the Solid UI', async () => {
    budgets.controlModels = await runControlModels({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      directory,
      errors,
    })
  })

  await step('Enter and Escape inside dimension fields apply, refuse and cancel', async () => {
    budgets.dimensionKeys = await dimensionFieldKeys({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      errors,
    })
  })

  await step('two tabs: the stale one is warned, overwrites nothing and keeps a copy', async () => {
    budgets.twoTabs = await twoTabConflict({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      errors,
    })
  })

  await step('latency of extrude, move and undo', async () => {
    budgets.latencyMs = await solidActionLatency({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      errors,
    })
    console.log('latency, ms', JSON.stringify(budgets.latencyMs))
  })

  await step('every enabled Solid palette command runs and Escape leads back', async () => {
    budgets.commandMatrix = await solidCommandMatrix({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      selections: process.env.SMOKE_FULL_MATRIX ? ['sketch', 'body', 'both'] : ['both'],
    })
  })

  await step('viewer palette commands change the camera and the renderer', async () => {
    budgets.viewerCommands = await viewerCommandEffects({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      errors,
    })
  })

  await step('superseded, cancelled, silent and crashed builds recover with one live worker', async () => {
    budgets.buildRecovery = await buildRecovery({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      errors,
    })
  })

  await step('a chamfer that does not fit is explained and marks its edge', async () => {
    budgets.refusedEdge = await refusedChamferMarksItsEdge({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      errors,
    })
  })

  await step('a bracket gets a G2 transition that survives Undo, a reload and STEP', async () => {
    budgets.bracketTransition = await bracketTransition({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      directory,
      errors,
    })
  })

  await step('a copy of a 240-body live array is released, deleted and restored after a reload', async () => {
    budgets.linkedArray = await linkedArrayEditing({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      errors,
    })
  })

  await step('a print job for a chosen machine lies centered on its bed', async () => {
    budgets.printJob = await printJobForMachine({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      errors,
    })
  })

  await step('a two-file project builds with its messages, saves its draft and survives a reload', async () => {
    budgets.project = await projectBuildsAndPersists({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      errors,
    })
  })

  await step('a tilted gizmo arm from a picked face drags in whole grid steps', async () => {
    budgets.tiltedGizmo = await dragTiltedGizmo({
      browser,
      origin: `http://127.0.0.1:${server.address().port}`,
      errors,
    })
  })

  await step(
    'opened workbenches, menus and dialogs pass the axe-core audit and look the same in both themes',
    async () => {
      const { audited, visual } = await auditOpenedSurfaces({
        browser,
        directory,
        updateBaseline,
        origin: `http://127.0.0.1:${server.address().port}`,
        axeRoute: AXE_ROUTE,
        errors,
      })
      budgets.accessibilityStates = audited
      budgets.visualSurfaces = visual
    },
  )

  assert.deepEqual(errors, [], 'no console errors or page errors')
  assert.equal(budgets.exampleBuild.outcome.status, 'published', budgets.exampleBuild.outcome.message)
  const result = {
    ok: true,
    renderSeam: 'recording',
    steps,
    budgets,
    operations: await operations(),
    viewport: await viewport(),
    errors,
  }
  await writeFile(path.join(directory, 'result.json'), JSON.stringify(result, null, 2) + '\n')
  if (process.env.GITHUB_STEP_SUMMARY) await appendFile(process.env.GITHUB_STEP_SUMMARY, timingTable(budgets))
  console.log(JSON.stringify({ ok: true, steps: steps.length, budgets }, null, 2))
} catch (error) {
  // An annotation is readable without the rights that the job log needs.
  if (process.env.GITHUB_ACTIONS) {
    const text = `${current}: ${error?.message ?? error}`.slice(0, 2000)
    console.log(`::error title=Browser smoke::${text.replace(/[%\r\n]/g, encodeURIComponent)}`)
  }
  if (page) {
    await page.screenshot({ path: path.join(directory, 'failure.png') }).catch(() => {})
    await writeFile(
      path.join(directory, 'failure.json'),
      JSON.stringify({ steps, budgets, errors, message: String(error?.stack ?? error) }, null, 2),
    ).catch(() => {})
  }
  throw error
} finally {
  await browser?.close()
  await new Promise(resolve => server.close(resolve))
}
