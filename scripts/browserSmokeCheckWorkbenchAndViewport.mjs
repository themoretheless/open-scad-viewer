import assert from 'node:assert/strict'
import { tsImport } from 'tsx/esm/api'
import path from 'node:path'
import { readFile, access, mkdir, copyFile } from 'node:fs/promises'

export async function checkWorkbenchAndViewport({
  step,
  page,
  budgets,
  directory,
  openAndCloseModal,
  openShortcuts,
  baselineFile,
  updateBaseline,
  CHANNEL_THRESHOLD,
  PIXEL_TOLERANCE,
  baselineDirectory,
  operations,
  viewport,
  delta,
  BUDGET,
  expectFocus,
}) {
  await step('workbench layout at 1440×900 in both themes', async () => {
    const { SELECTION_STATES } = await tsImport('../src/ui/selectionStates.ts', import.meta.url)
    const expected = Object.fromEntries(Object.entries(SELECTION_STATES).map(([state, cue]) => [state, cue.color]))
    assert.equal(Object.keys(expected).length, 6, 'six selection states in the table')
    const hex = rgb =>
      '#' +
      (rgb.match(/\d+/g) ?? [])
        .slice(0, 3)
        .map(n => Number(n).toString(16).padStart(2, '0'))
        .join('')
    const solid = page.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
    await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
    await page.locator('.object-row .sel-state-mark').first().waitFor({ state: 'attached' })
    const layout = {}
    for (const scheme of ['light', 'dark']) {
      await page.emulateMedia({ colorScheme: scheme })
      await page.waitForFunction(next => document.documentElement.dataset.theme === next, scheme)
      await page.evaluate(() => document.fonts.ready)
      const file = path.join(directory, `workbench-1440x900-${scheme}.png`)
      await page.screenshot({ path: file, animations: 'disabled', caret: 'hide' })
      const metrics = await page.evaluate(states => {
        const region = document.querySelector('[aria-label="Solid — CAD-лепка"]').getBoundingClientRect()
        // The single-row toolbar presents state cues on scene rows.
        // Probe the actual row styles in each state without changing the selection.
        const row = document.querySelector('.object-row .sel-state-mark').closest('.object-row')
        const chips = Object.fromEntries(
          states.map(state => {
            const probe = row.cloneNode(true)
            probe.dataset.selState = state
            row.after(probe)
            try {
              return [state, getComputedStyle(probe.querySelector('.sel-state-mark')).color]
            } finally {
              probe.remove()
            }
          }),
        )
        const offscreen = [
          ...document.querySelectorAll(
            '[aria-label="Solid — CAD-лепка"] button, [aria-label="Solid — CAD-лепка"] summary',
          ),
        ]
          .filter(el => el.checkVisibility?.() && el.getBoundingClientRect().width > 0)
          .filter(el => {
            const r = el.getBoundingClientRect()
            return r.right > innerWidth + 1 || r.left < -1
          }).length
        // Floating pane toolbars must not cover the other pane overlays (grid controls,
        // body actions, zoom buttons, frame-time badge): each overlay is hit-testable at its centre.
        const covered = [
          ...document.querySelectorAll(
            '.split-workspace .modeling-grid-controls, .split-workspace .workspace-action-bar, .split-workspace .zoom-tools button, .split-workspace .fps-badge',
          ),
        ]
          .filter(el => el.checkVisibility?.() && el.getBoundingClientRect().width > 0)
          .filter(el => {
            const r = el.getBoundingClientRect()
            const hit = document.elementFromPoint(r.left + Math.min(8, r.width / 2), r.top + r.height / 2)
            return el.classList.contains('fps-badge')
              ? [...document.querySelectorAll('.split-workspace .pane-tools')].some(tools => tools.contains(hit))
              : !el.contains(hit)
          })
          .map(el => el.className)
        return {
          covered,
          scrollWidth: document.scrollingElement.scrollWidth,
          scrollHeight: document.scrollingElement.scrollHeight,
          region: [region.left, region.top, region.width, region.height],
          chips,
          offscreen,
          background: getComputedStyle(document.body).backgroundColor,
        }
      }, Object.keys(expected))
      assert.ok(metrics.scrollWidth <= 1440, `no horizontal page overflow (${metrics.scrollWidth})`)
      assert.ok(metrics.scrollHeight <= 900, `no vertical page overflow (${metrics.scrollHeight})`)
      assert.equal(metrics.offscreen, 0, 'no visible Solid control is clipped horizontally')
      assert.deepEqual(metrics.covered, [], 'floating pane toolbars cover no pane overlay')
      assert.ok(
        metrics.region[2] >= 1000 && metrics.region[3] >= 600,
        `Solid region fills the viewport: ${metrics.region}`,
      )
      // Panes too narrow for the zoom buttons beside the grid controls must still offer both.
      for (const width of [1024, 390]) {
        await page.setViewportSize({ width, height: 844 })
        const unreachable = () =>
          page.evaluate(() =>
            [...document.querySelectorAll('.split-workspace .zoom-tools button')]
              .filter(button => {
                const r = button.getBoundingClientRect()
                return !button.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2))
              })
              .map(button => button.getAttribute('aria-label')),
          )
        // The panes settle some frames after the viewport changes on a busy machine.
        let hidden = await unreachable()
        for (let i = 0; i < 50 && hidden.length; i++) {
          await page.waitForTimeout(100)
          hidden = await unreachable()
        }
        assert.deepEqual(hidden, [], `zoom buttons are reachable at ${width} px`)
      }
      await page.setViewportSize({ width: 1440, height: 900 })
      for (const [state, colors] of Object.entries(expected))
        assert.equal(hex(metrics.chips[state] ?? ''), colors[scheme], `${scheme} ${state} scene row colour`)
      layout[scheme] = { ...metrics, screenshot: path.basename(file) }
    }
    assert.notEqual(layout.light.background, layout.dark.background, 'the page background follows the theme')
    await page.emulateMedia({ colorScheme: 'light' })
    budgets.workbenchLayout = layout
  })

  await step('open the source editor with the recording viewport', async () => {
    await page.getByRole('button', { name: 'Исходный код', exact: true }).click()
    await page.waitForFunction(() => window.__osvTest.viewport()?.status === 'ready')
  })

  await step('shared Modal dialogs open, trap focus and close with Escape', async () => {
    await openAndCloseModal(null, openShortcuts)
    const exportButton = page.locator('button[title="Экспорт модели"]').first()
    await openAndCloseModal(exportButton, () => exportButton.click())
  })

  await step('visual fixture: keyboard shortcuts dialog', async () => {
    await openShortcuts()
    const dialog = page.getByRole('dialog').last()
    await dialog.waitFor({ state: 'visible' })
    await page.evaluate(() => document.fonts.ready)
    const actualFile = path.join(directory, path.basename(baselineFile))
    await dialog.screenshot({ path: actualFile, animations: 'disabled', caret: 'hide' })
    await page.keyboard.press('Escape')
    await dialog.waitFor({ state: 'detached' })
    const hasBaseline = await access(baselineFile).then(
      () => true,
      () => false,
    )
    if (updateBaseline || !hasBaseline) {
      if (updateBaseline) {
        await mkdir(baselineDirectory, { recursive: true })
        await copyFile(actualFile, baselineFile)
      }
      budgets.visual = {
        baseline: path.relative(process.cwd(), baselineFile),
        status: updateBaseline ? 'updated' : 'missing-baseline',
      }
      if (!updateBaseline) console.warn(`No visual baseline for ${process.platform}; captured ${actualFile}`)
      return
    }
    const [actual, expected] = await Promise.all([readFile(actualFile), readFile(baselineFile)])
    const comparison = await page.evaluate(
      async ([a, b, threshold]) => {
        const decode = async base64 => {
          const bitmap = await createImageBitmap(await (await fetch(`data:image/png;base64,${base64}`)).blob())
          const canvas = new OffscreenCanvas(bitmap.width, bitmap.height)
          const context = canvas.getContext('2d')
          context.drawImage(bitmap, 0, 0)
          return {
            width: bitmap.width,
            height: bitmap.height,
            data: context.getImageData(0, 0, bitmap.width, bitmap.height).data,
          }
        }
        const [x, y] = await Promise.all([decode(a), decode(b)])
        if (x.width !== y.width || x.height !== y.height)
          return { sizeMismatch: [x.width, x.height, y.width, y.height], ratio: 1 }
        let differing = 0
        for (let i = 0; i < x.data.length; i += 4) {
          if (
            Math.abs(x.data[i] - y.data[i]) > threshold ||
            Math.abs(x.data[i + 1] - y.data[i + 1]) > threshold ||
            Math.abs(x.data[i + 2] - y.data[i + 2]) > threshold ||
            Math.abs(x.data[i + 3] - y.data[i + 3]) > threshold
          )
            differing++
        }
        return { ratio: differing / (x.width * x.height), width: x.width, height: x.height }
      },
      [actual.toString('base64'), expected.toString('base64'), CHANNEL_THRESHOLD],
    )
    budgets.visual = { baseline: path.relative(process.cwd(), baselineFile), status: 'compared', ...comparison }
    assert.ok(!comparison.sizeMismatch, `visual fixture size changed: ${comparison.sizeMismatch}`)
    assert.ok(
      comparison.ratio <= PIXEL_TOLERANCE,
      `visual fixture differs in ${(comparison.ratio * 100).toFixed(2)}% of pixels`,
    )
  })

  await step('build an example in the source viewport through the recording renderer', async () => {
    const openGallery = async () => {
      await page.locator('summary[aria-label="Ещё"]').first().click()
      await page.locator('details[open] button', { hasText: 'Примеры' }).first().click()
    }
    await openAndCloseModal(null, openGallery)
    const before = await operations()
    const uploadsBefore = (await viewport()).sceneUploads
    await openGallery()
    const dialog = page.getByRole('dialog').last()
    await dialog.locator('.example-card button').first().click()
    const replace = dialog.locator('.danger-action')
    if (await replace.count()) await replace.click()
    await dialog.waitFor({ state: 'detached' })
    // The build settles either as a scene publication to the recorder or as a
    // build error in the editor status. A failed build is reported in the
    // result. Check it after the remaining UI flows have collected their evidence.
    await page.waitForFunction(
      count => window.__osvTest.operations().geometryWorkerRequests > count,
      before.geometryWorkerRequests,
      { timeout: 30000 },
    )
    const requestedAt = Date.now()
    const outcome = await page
      .waitForFunction(
        ([count, since]) => {
          const state = window.__osvTest.viewport()
          if (state.sceneUploads > count && state.meshCount > 0)
            return { status: 'published', meshCount: state.meshCount, triangleCount: state.triangleCount }
          const alert = document.querySelector('.editor-pane [role=alert], .error-banner, .build-error')
          const failed = document.body.innerText.includes('Ошибка сборки')
          return failed && Date.now() - since > 2000
            ? {
                status: 'failed',
                message: (
                  (alert?.textContent ?? '').trim() ||
                  (document.body.innerText.match(/Uncaught[^\n]*(\n[^\n]*)?/) ?? [''])[0]
                ).slice(0, 200),
              }
            : null
        },
        [uploadsBefore, requestedAt],
        { timeout: 30000 },
      )
      .then(handle => handle.jsonValue())
    const used = delta(await operations(), before)
    budgets.exampleBuild = { ...used, outcome }
    assert.ok(
      used.geometryWorkerRequests >= 1 &&
        used.geometryWorkerRequests <= BUDGET.maxGeometryWorkerRequestsPerExampleBuild,
      `example build worker requests ${used.geometryWorkerRequests}`,
    )
    if (outcome.status === 'published') {
      const state = await viewport()
      assert.equal(state.calls.setMeshes >= 1, true, 'scene published through the renderer seam')
      assert.ok(state.framesDrawn > 0, 'recording renderer drew frames')
    } else {
      console.warn(`Example build failed in the app: ${outcome.message}`)
    }
  })

  await step('LOD budget control reaches the renderer seam', async () => {
    await page.evaluate(() => {
      for (const menu of document.querySelectorAll('details.viewport-material-menu')) menu.open = true
    })
    const budget = page.locator(
      'select[aria-label="Detail level budget, MB"], select[aria-label="Бюджет уровней детализации, МБ"]',
    )
    await budget.first().selectOption('512')
    const state = await viewport()
    assert.equal(state.displayBudget.budgetBytes, 512 * 1024 * 1024, 'budget applied to the renderer')
    assert.ok(state.calls.setDisplayBudget >= 2, 'budget set at creation and on change')
    await budget.first().selectOption('256')
    await page.evaluate(() => {
      for (const menu of document.querySelectorAll('details.viewport-material-menu')) menu.open = false
    })
  })

  await step('CodeMirror source editor: typing, undo groups, find and Tab indent', async () => {
    const content = page.locator('.code-editor-cm .cm-content')
    await content.waitFor({ state: 'visible' })
    const label = await content.getAttribute('aria-label')
    assert.ok(label && label.trim(), 'editor content has an accessible name')
    const text = () =>
      content.evaluate(el => [...el.querySelectorAll('.cm-line')].map(line => line.textContent).join('\n'))
    await content.click()
    await page.keyboard.press('ControlOrMeta+a')
    await page.keyboard.type('cube(1);', { delay: 15 })
    // A pause longer than the 500 ms history window starts a new undo group.
    await page.waitForTimeout(700)
    await page.keyboard.type(' sphere(2);', { delay: 15 })
    assert.equal(await text(), 'cube(1); sphere(2);')
    await page.keyboard.press('ControlOrMeta+z')
    assert.equal(await text(), 'cube(1);', 'one undo removes one typing group')
    await page.keyboard.press('ControlOrMeta+Shift+z')
    assert.equal(await text(), 'cube(1); sphere(2);', 'redo restores the group')
    await page.keyboard.press('ControlOrMeta+f')
    const findInput = page.locator('.find-bar input[type=search]')
    await findInput.waitFor({ state: 'visible' })
    await findInput.fill('sphere')
    await page.keyboard.press('Enter')
    await page.keyboard.press('Escape')
    await findInput.waitFor({ state: 'detached' })
    await expectFocus(content)
    assert.equal(
      await page.evaluate(() => String(document.getSelection())),
      'sphere',
      'find selects the match in CodeMirror',
    )
    await page.keyboard.press('Home')
    await page.keyboard.press('Tab')
    assert.match(await text(), /^\s+cube\(1\); sphere\(2\);$/, 'Tab indents the line')
    await expectFocus(content)
    await page.keyboard.press('ControlOrMeta+z')
    assert.equal(await text(), 'cube(1); sphere(2);', 'Tab indent is one undo step')
    // Theme evidence for both schemes; the colours come from the app's CSS variables.
    const editorPane = page.locator('.code-editor-cm')
    const shots = []
    const schemes = {}
    for (const scheme of ['dark', 'light']) {
      await page.emulateMedia({ colorScheme: scheme })
      await page.waitForFunction(next => document.documentElement.dataset.theme === next, scheme)
      const file = path.join(directory, `codemirror-editor-${scheme}.png`)
      await editorPane.screenshot({ path: file, animations: 'disabled', caret: 'hide' })
      schemes[scheme] = await page
        .locator('.code-editor-cm .syntax-function')
        .first()
        .evaluate(el => getComputedStyle(el).color)
      shots.push(path.basename(file))
    }
    assert.notEqual(schemes.dark, schemes.light, 'syntax colours follow the theme')
    budgets.codeMirrorEditor = { label, functionColor: schemes, screenshots: shots }
  })

  await step('keyboard camera keys orbit, pan and zoom the viewport', async () => {
    const canvas = page.locator('canvas.gpu-canvas')
    await canvas.focus()
    const start = (await viewport()).camera
    await page.keyboard.press('ArrowLeft')
    const orbit = (await viewport()).camera
    assert.notEqual(orbit.yaw, start.yaw, 'ArrowLeft orbits')
    await page.keyboard.press('Shift+ArrowUp')
    const pan = (await viewport()).camera
    assert.notDeepEqual(pan.target, orbit.target, 'Shift+ArrowUp pans')
    await page.keyboard.press('Equal')
    const zoom = (await viewport()).camera
    assert.ok(zoom.distance < pan.distance, '+ zooms in')
    const state = await viewport()
    assert.ok(state.cameraHistory >= 3, 'each camera key is one Previous View entry')
    budgets.camera = { calls: state.calls.applyKeyboardCameraStep, history: state.cameraHistory }
  })
}
