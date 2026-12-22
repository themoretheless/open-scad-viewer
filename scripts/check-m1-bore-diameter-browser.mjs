import assert from 'node:assert/strict'
import { mkdir, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { createServer as createViteServer } from 'vite'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'

const directory = path.resolve(process.argv[2] ?? '/tmp/t04-2-m1-browser')
const m1Path = path.resolve('crates/cad-step/tests/fixtures/offset-bore-ap214.step')
const m1PairPath = path.resolve('crates/cad-step/tests/fixtures/offset-bore-pair-ap214.step')
const chromeDefault = '/Applications/Google Chrome Dev.app/Contents/MacOS/Google Chrome Dev'
const executablePath = process.env.CHROMIUM_EXECUTABLE || chromeDefault

const V_8 = 48000 - 12 * Math.PI * 16
const V_10 = 48000 - 12 * Math.PI * 25

function parseReportedVolume(text) {
  const match = text.match(/(?:Объём|Volume)\s*·\s*([0-9.eE+-]+)/)
  assert.ok(match, `expected volume in direct report: ${text}`)
  return Number(match[1])
}

async function openMenu(page) {
  const menu = page.locator('#solid-topbar-slot details.file-menu > summary')
  await menu.waitFor({ state: 'visible', timeout: 15000 })
  if (await menu.evaluate(e => !e.parentElement.open)) await menu.click()
  await page.waitForFunction(() => document.querySelector('#solid-topbar-slot details.file-menu')?.open === true, {
    timeout: 5000,
  })
  return menu
}

async function closeMenu(page) {
  const menu = page.locator('#solid-topbar-slot details.file-menu > summary')
  if ((await menu.count()) && (await menu.evaluate(e => e.parentElement.open))) await menu.click()
}

async function ensureDirectOpen(page) {
  await openMenu(page)
  const trigger = page.getByTestId('direct-open')
  await trigger.waitFor({ state: 'visible', timeout: 15000 })
  if ((await trigger.getAttribute('aria-expanded')) !== 'true') await trigger.click()
}

async function waitSolidReady(page, solid) {
  await page.waitForFunction(() => !document.body.innerText.includes('Восстанавливаю геометрию'), { timeout: 30000 })
  for (const name of ['history-restore', 'primitive-build', 'display-refinement']) {
    const status = solid.getByRole('status', { name, exact: true })
    if (await status.count()) await status.waitFor({ state: 'hidden', timeout: 30000 }).catch(() => {})
  }
}

async function selectBoreFaceByMouse(page, solid) {
  const faceBtn = solid.locator('[data-solid-control="picking.face"]')
  await faceBtn.waitFor({ state: 'visible', timeout: 10000 })
  await faceBtn.click()
  const faceSelect = solid.getByRole('combobox', { name: 'Выбрать грань', exact: true })
  await faceSelect.waitFor({ state: 'visible', timeout: 15000 })
  await page.waitForFunction(el => el.options.length > 1 && !el.disabled, await faceSelect.elementHandle(), {
    timeout: 30000,
  })
  const candidates = await faceSelect.evaluate(el =>
    [...el.options]
      .filter(o => Number(o.value) >= 0)
      .map(o => ({ value: Number(o.value), label: o.textContent ?? '' })),
  )
  // Close file menu before clicking viewport polygons so the dropdown cannot occlude the canvas.
  await closeMenu(page)
  const polys = await page.locator('svg polygon[data-triangle]').evaluateAll(nodes =>
    nodes.map((n, domIndex) => {
      const r = n.getBoundingClientRect()
      const pts = (n.getAttribute('points') ?? '')
        .trim()
        .split(/\s+/)
        .map(s => s.split(',').map(Number))
        .filter(a => a.length === 2 && a.every(Number.isFinite))
      const svg = n.ownerSVGElement
      let cx = r.x + r.width / 2
      let cy = r.y + r.height / 2
      if (svg && pts.length >= 3) {
        const ctm = svg.getScreenCTM()
        if (ctm) {
          const sx = pts.reduce((a, p) => a + p[0], 0) / pts.length
          const sy = pts.reduce((a, p) => a + p[1], 0) / pts.length
          const pt = new DOMPoint(sx, sy).matrixTransform(ctm)
          cx = pt.x
          cy = pt.y
        }
      }
      return {
        domIndex,
        triangle: Number(n.getAttribute('data-triangle')),
        cx,
        cy,
        area: r.width * r.height,
        body: n.getAttribute('data-body') ?? '',
      }
    }),
  )
  // Click triangles from front to back (reverse DOM order) using the true triangle centroid.
  // Check faceSelect value immediately (no menu toggling on misses).
  const hitFaces = new Set()
  const borePicked = async () => {
    await ensureDirectOpen(page)
    const count = await page.getByTestId('direct-diameter').count()
    if (count > 0) return true
    await closeMenu(page)
    return false
  }
  let chosen = null
  const ordered = [...polys].reverse()
  for (const p of ordered) {
    // Only click points whose top element is a body polygon (not overlays/toolbars).
    const hitInfo = await page.evaluate(
      ({ x, y }) => {
        const el = document.elementFromPoint(x, y)
        return el?.tagName === 'polygon' && el.hasAttribute('data-triangle')
          ? Number(el.getAttribute('data-triangle'))
          : null
      },
      { x: p.cx, y: p.cy },
    )
    if (hitInfo === null) continue
    await page.mouse.click(p.cx, p.cy)
    await page.waitForTimeout(60)
    const val = await faceSelect.inputValue()
    if (val === '-1' || hitFaces.has(val)) continue
    hitFaces.add(val)
    const label = candidates.find(c => String(c.value) === val)?.label ?? val
    if (await borePicked(val)) {
      chosen = { method: 'mouse-polygon', triangle: hitInfo, face: Number(val), label, cx: p.cx, cy: p.cy }
      break
    }
  }
  if (chosen) return chosen
  // Fallback: inspect via face combobox and report honestly.
  await ensureDirectOpen(page)
  for (const c of candidates) {
    await faceSelect.selectOption(String(c.value))
    await page.waitForTimeout(120)
    if (await page.getByTestId('direct-diameter').count()) {
      return { method: 'face-select-fallback', face: c.value, label: c.label }
    }
  }
  const directSel = page.getByTestId('direct-selection')
  if (await directSel.count()) {
    for (let i = 1; i <= Math.max(candidates.length, 10); i++) {
      await directSel.fill(String(i))
      await directSel.dispatchEvent('input')
      await page.waitForTimeout(120)
      if (await page.getByTestId('direct-diameter').count()) {
        return { method: 'direct-selection-fallback', index: i }
      }
    }
  }
  throw new Error('Could not select cylindrical bore face (direct-diameter did not appear)')
}

async function enterDiameterKeyboard(page, text) {
  const input = page.getByTestId('direct-diameter')
  await input.waitFor({ state: 'visible', timeout: 10000 })
  await input.focus()
  await page.keyboard.press('ControlOrMeta+A')
  await page.keyboard.insertText(text)
  await input.dispatchEvent('change')
}

async function importStepFile(page, solid, filePath) {
  await openMenu(page)
  await page.getByTestId('solid-step-input').setInputFiles(filePath)
  await page.waitForFunction(
    () => {
      const el = document.querySelector('[data-testid="solid-step-input"]')
      return el && el.value === ''
    },
    { timeout: 60000 },
  )
  await waitSolidReady(page, solid)
  await closeMenu(page)
}

async function runScenario() {
  await mkdir(directory, { recursive: true })
  const vite = await createViteServer({
    configFile: path.resolve('vite.cad-candidate.config.mjs'),
    server: { host: '127.0.0.1', port: 0 },
    logLevel: 'error',
  })
  await vite.listen()
  const address = vite.httpServer.address()
  const origin = `http://127.0.0.1:${address.port}`

  let browser
  const errors = []
  const report = { origin, steps: {}, passed: false }

  try {
    const { playwright } = await loadQualificationPlaywrightPackage()
    browser = await playwright.chromium.launch({
      headless: true,
      executablePath,
      args: ['--enable-unsafe-webgpu'],
    })
    const context = await browser.newContext({
      viewport: { width: 1440, height: 960 },
      locale: 'ru-RU',
      acceptDownloads: true,
    })
    const page = await context.newPage()
    page.on('pageerror', e => errors.push(`pageerror: ${e.stack ?? e.message}`))
    page.on('console', m => {
      if (m.type() === 'error') errors.push(`console.error: ${m.text()}`)
    })
    await page.addInitScript(() => {
      localStorage.setItem('scad-lang', 'ru')
      const NativeWorker = window.Worker
      window.__heldDirect = []
      window.__holdDirect = false
      window.Worker = class extends NativeWorker {
        constructor(...args) {
          super(...args)
          this.addEventListener('message', e => {
            if (window.__holdDirect && e.data?.kind === 'directHistory' && e.data?.ok) {
              // Replaced via postMessage wrapper below; kept for visibility.
              window.__lastDirectHeld = true
            }
          })
        }
        postMessage(message, ...args) {
          if (window.__holdDirect && message?.job?.kind === 'directHistory') {
            window.__heldDirect.push({ message, target: this })
            return
          }
          return super.postMessage(message, ...args)
        }
      }
    })

    await page.goto(origin + '/?renderSeam=recording', { waitUntil: 'load' })
    const solid = page.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
    if (!(await solid.isVisible().catch(() => false))) {
      await page.getByRole('button', { name: 'Solid', exact: true }).click()
    }
    await solid.waitFor({ state: 'visible', timeout: 30000 })
    await waitSolidReady(page, solid)

    // 1. Import M1 plate (80x50x12, Ø8)
    await importStepFile(page, solid, m1Path)
    const pick1 = await selectBoreFaceByMouse(page, solid)
    assert.equal(pick1.method, 'mouse-polygon', `expected mouse pick for M1 bore, got ${pick1.method}`)
    const d0 = await page.getByTestId('direct-diameter').inputValue()
    report.steps.importAndPick = { pick: pick1, initialDiameter: d0 }
    assert.ok(Math.abs(Number(d0) - 8) < 1e-4, `expected Ø8, got ${d0}`)

    // 2. Edit Ø8 -> Ø10 via keyboard, preview & verify affected faces + volume
    await enterDiameterKeyboard(page, '10')
    await page.getByTestId('direct-preview').click()
    await page.getByTestId('direct-apply').waitFor({ state: 'visible', timeout: 45000 })
    const driven = await page.getByTestId('direct-driven').textContent()
    const report10 = await page.getByTestId('direct-report').textContent()
    const vol10 = parseReportedVolume(report10 ?? '')
    assert.ok(Math.abs(vol10 - V_10) < 0.05, `expected V_10=${V_10}, got ${vol10}`)
    await page.getByTestId('direct-apply').click()
    await page.getByTestId('direct-apply').waitFor({ state: 'hidden', timeout: 30000 })
    report.steps.resizeTo10 = { vol10, driven }

    // 3. Undo -> Ø8, Redo -> Ø10 in DirectEditPanel
    await page.getByTestId('direct-undo').click()
    await page.getByTestId('direct-apply').waitFor({ state: 'visible', timeout: 45000 })
    const reportUndo = await page.getByTestId('direct-report').textContent()
    assert.ok(
      reportUndo?.includes('Шаги · 0') || reportUndo?.includes('Steps · 0'),
      `expected undo to step 0, got ${reportUndo}`,
    )
    await page.getByTestId('direct-apply').click()
    await page.getByTestId('direct-apply').waitFor({ state: 'hidden', timeout: 30000 })
    const pickAfterUndo = await selectBoreFaceByMouse(page, solid)
    assert.equal(pickAfterUndo.method, 'mouse-polygon')
    const dAfterUndo = await page.getByTestId('direct-diameter').inputValue()
    assert.ok(Math.abs(Number(dAfterUndo) - 8) < 1e-4, `expected undo Ø8, got ${dAfterUndo}`)

    await page.getByTestId('direct-redo').click()
    await page.getByTestId('direct-apply').waitFor({ state: 'visible', timeout: 45000 })
    const reportRedo = await page.getByTestId('direct-report').textContent()
    const volRedo = parseReportedVolume(reportRedo ?? '')
    assert.ok(Math.abs(volRedo - V_10) < 0.05, `expected redo V_10=${V_10}, got ${volRedo}`)
    await page.getByTestId('direct-apply').click()
    await page.getByTestId('direct-apply').waitFor({ state: 'hidden', timeout: 30000 })
    report.steps.undoRedo = { diameterAfterUndo: dAfterUndo, volRedo }

    // 4. Late confirmation after Cancel: hold worker call, click Cancel, then release
    // the held request/response and verify no preview opens and diameter stays Ø10.
    const pickBeforeCancel = await selectBoreFaceByMouse(page, solid)
    assert.equal(pickBeforeCancel.method, 'mouse-polygon')
    await enterDiameterKeyboard(page, '12')
    await page.evaluate(() => {
      window.__holdDirect = true
      window.__heldDirect = []
    })
    await page.getByTestId('direct-preview').click()
    await page.waitForFunction(() => window.__heldDirect.length === 1, { timeout: 10000 })
    await page.getByTestId('direct-cancel').click()
    await page.evaluate(() => {
      window.__holdDirect = false
      const held = window.__heldDirect
      window.__heldDirect = []
      for (const item of held) item.target.postMessage(item.message)
    })
    await page.waitForTimeout(400)
    assert.equal(await page.getByTestId('direct-apply').count(), 0, 'cancelled preview must not show apply')
    assert.equal(await page.getByTestId('direct-report').count(), 0, 'cancelled preview must not show report')
    const pickAfterCancel = await selectBoreFaceByMouse(page, solid)
    assert.equal(pickAfterCancel.method, 'mouse-polygon')
    const dAfterCancel = await page.getByTestId('direct-diameter').inputValue()
    assert.ok(Math.abs(Number(dAfterCancel) - 10) < 1e-4, `expected Ø10 after cancel, got ${dAfterCancel}`)
    report.steps.cancelDropsPending = { dAfterCancel }

    // 5. Save project JSON and export AP242 STEP
    await openMenu(page)
    const jsonDlPromise = page.waitForEvent('download')
    await page.getByRole('button', { name: 'Скачать проект JSON', exact: true }).click()
    const jsonDl = await jsonDlPromise
    const jsonPath = path.join(directory, 'm1-edited.json')
    await jsonDl.saveAs(jsonPath)

    const stepDlPromise = page.waitForEvent('download')
    await page.getByTestId('step-export-current').click()
    const warn = page.getByTestId('step-export-warning')
    if (
      await warn.waitFor({ state: 'visible', timeout: 5000 }).then(
        () => true,
        () => false,
      )
    ) {
      await page.getByTestId('step-export-confirm').click()
    }
    const stepDl = await stepDlPromise
    const stepPath = path.join(directory, 'm1-edited-ap242.step')
    await stepDl.saveAs(stepPath)
    report.steps.savedFiles = { jsonPath, stepPath }

    // 6. Reopen saved JSON in a fresh page -> verify Ø10 preserved
    const page2 = await context.newPage()
    page2.on('pageerror', e => errors.push(`page2 pageerror: ${e.stack ?? e.message}`))
    await page2.addInitScript(() => localStorage.setItem('scad-lang', 'ru'))
    await page2.goto(origin + '/?renderSeam=recording', { waitUntil: 'load' })
    const solid2 = page2.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
    if (!(await solid2.isVisible().catch(() => false))) {
      await page2.getByRole('button', { name: 'Solid', exact: true }).click()
    }
    await solid2.waitFor({ state: 'visible', timeout: 30000 })
    await waitSolidReady(page2, solid2)
    await openMenu(page2)
    await page2.locator('input[accept=".json,application/json"]').setInputFiles(jsonPath)
    await waitSolidReady(page2, solid2)
    await closeMenu(page2)
    await solid2.getByRole('tab', { name: 'Сцена', exact: true }).click()
    await solid2.locator('li.object-row > button').first().waitFor({ state: 'visible', timeout: 15000 })
    await solid2.locator('li.object-row > button').first().click()
    const pickJson = await selectBoreFaceByMouse(page2, solid2)
    assert.equal(pickJson.method, 'mouse-polygon', `expected mouse pick for JSON bore, got ${pickJson.method}`)
    const dJson = await page2.getByTestId('direct-diameter').inputValue()
    assert.ok(Math.abs(Number(dJson) - 10) < 1e-4, `expected reopened JSON Ø10, got ${dJson}`)
    report.steps.reopenJson = { pick: pickJson, diameter: dJson }
    await page2.close()

    // 7. Reopen exported AP242 STEP in a fresh page -> edit Ø10 -> Ø8 via keyboard
    const page3 = await context.newPage()
    page3.on('pageerror', e => errors.push(`page3 pageerror: ${e.stack ?? e.message}`))
    await page3.addInitScript(() => localStorage.setItem('scad-lang', 'ru'))
    await page3.goto(origin + '/?renderSeam=recording', { waitUntil: 'load' })
    const solid3 = page3.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
    if (!(await solid3.isVisible().catch(() => false))) {
      await page3.getByRole('button', { name: 'Solid', exact: true }).click()
    }
    await solid3.waitFor({ state: 'visible', timeout: 30000 })
    await waitSolidReady(page3, solid3)
    await importStepFile(page3, solid3, stepPath)
    const pickStep = await selectBoreFaceByMouse(page3, solid3)
    assert.equal(pickStep.method, 'mouse-polygon', `expected mouse pick for AP242 bore, got ${pickStep.method}`)
    const dStep = await page3.getByTestId('direct-diameter').inputValue()
    assert.ok(Math.abs(Number(dStep) - 10) < 1e-4, `expected reopened AP242 Ø10, got ${dStep}`)
    await enterDiameterKeyboard(page3, '8')
    await page3.getByTestId('direct-preview').click()
    await page3.getByTestId('direct-apply').waitFor({ state: 'visible', timeout: 45000 })
    const reportBack8 = await page3.getByTestId('direct-report').textContent()
    const volBack8 = parseReportedVolume(reportBack8 ?? '')
    assert.ok(Math.abs(volBack8 - V_8) < 0.05, `expected back-to-8 V_8=${V_8}, got ${volBack8}`)
    await page3.getByTestId('direct-apply').click()
    await page3.getByTestId('direct-apply').waitFor({ state: 'hidden', timeout: 30000 })
    report.steps.reopenStepAndReturn8 = { pick: pickStep, diameterBefore: dStep, volBack8 }
    await page3.close()

    // 8. Adjacent hole pair: entering Ø20 (+6 mm radius) must fail cleanly without mutation
    const page4 = await context.newPage()
    page4.on('pageerror', e => errors.push(`page4 pageerror: ${e.stack ?? e.message}`))
    await page4.addInitScript(() => localStorage.setItem('scad-lang', 'ru'))
    await page4.goto(origin + '/?renderSeam=recording', { waitUntil: 'load' })
    const solid4 = page4.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
    if (!(await solid4.isVisible().catch(() => false))) {
      await page4.getByRole('button', { name: 'Solid', exact: true }).click()
    }
    await solid4.waitFor({ state: 'visible', timeout: 30000 })
    await waitSolidReady(page4, solid4)
    await importStepFile(page4, solid4, m1PairPath)
    const pickPair = await selectBoreFaceByMouse(page4, solid4)
    assert.equal(pickPair.method, 'mouse-polygon', `expected mouse pick for pair bore, got ${pickPair.method}`)
    await enterDiameterKeyboard(page4, '20')
    await page4.getByTestId('direct-preview').click()
    await page4.getByTestId('direct-error').waitFor({ state: 'visible', timeout: 45000 })
    const errText = await page4.getByTestId('direct-error').textContent()
    assert.ok(errText && errText.trim().length > 0, 'expected non-empty error for adjacent hole collision')
    assert.equal(await page4.getByTestId('direct-apply').count(), 0, 'collision must not offer apply')
    report.steps.adjacentHoleRefused = { pick: pickPair, error: errText }
    await page4.close()

    assert.deepEqual(errors, [], `unexpected browser errors: ${errors.join('\n')}`)
    report.passed = true
    await writeFile(path.join(directory, 'report.json'), JSON.stringify(report, null, 2) + '\n')
    console.log(JSON.stringify(report, null, 2))
  } finally {
    await browser?.close()
    await vite.close()
  }
}

runScenario().catch(err => {
  console.error(err)
  process.exit(1)
})
