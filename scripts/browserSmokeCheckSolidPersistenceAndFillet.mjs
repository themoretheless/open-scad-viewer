import assert from 'node:assert/strict'
import path from 'node:path'
import { readFile } from 'node:fs/promises'

export async function checkSolidPersistenceAndFillet({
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
}) {
  // C3 in the browser: edits, Undo/Redo of all of them, draft restore after reload,
  // STEP export with the expected extents and reopening the file through STEP import.
  await step('edits survive Undo/Redo and a reload, export to STEP and reopen', async () => {
    const bodiesNow = await bodies()
    const undo = page.locator('#solid-topbar-slot').getByRole('button', { name: 'Отменить · Ctrl/⌘ Z', exact: true })
    const redo = page
      .locator('#solid-topbar-slot')
      .getByRole('button', { name: 'Повторить · Ctrl/⌘ Shift Z', exact: true })
    const edits = 4 // two rectangles and two extrusions in this session
    for (let i = 0; i < edits; i++) {
      await undo.click()
      await ready()
    }
    const bodiesUndone = await bodies()
    assert.ok(bodiesUndone < bodiesNow, 'undo removes the extruded bodies')
    for (let i = 0; i < edits; i++) {
      await redo.click()
      await ready()
    }
    await waitBodies('count === value', bodiesNow)
    await page
      .locator('#solid-topbar-slot')
      .getByRole('status', { name: 'Сохранено в браузере', exact: true })
      .waitFor()
    await page.reload()
    await solid.waitFor({ timeout: 20000 })
    await ready()
    await waitBodies('count === value', bodiesNow)

    // Assembly STEP has no place for sketches: it asks before saving, and a refusal saves nothing.
    let saved = 0
    const countSaved = () => saved++
    page.on('download', countSaved)
    await page.locator('#solid-topbar-slot').locator('details.file-menu > summary').click()
    await page
      .locator('#solid-topbar-slot')
      .getByRole('button', { name: 'STEP сборки · тела и группы', exact: true })
      .click()
    await page.locator('[data-step-loss=drawing]').waitFor()
    await page.locator('.step-loss').getByRole('button', { name: 'Отмена', exact: true }).click()
    await page.locator('.step-loss').waitFor({ state: 'detached' })
    assert.equal(saved, 0, 'a refused export saves no file')
    page.off('download', countSaved)
    await page.locator('#solid-topbar-slot').locator('details.file-menu > summary').click()
    await solid.locator('polygon[data-body]').first().click({ force: true })
    await page.waitForFunction(() => document.body.innerText.includes('Выбрано: 1'))
    await page.locator('#solid-topbar-slot').locator('details.file-menu > summary').click()
    const downloadPromise = page.waitForEvent('download', { timeout: 30000 })
    await page
      .locator('#solid-topbar-slot')
      .getByRole('button', { name: 'STEP выбранного тела · текущая геометрия', exact: true })
      .click()
    const download = await downloadPromise
    const stepFile = path.join(directory, 'scenario-assembly.step')
    await download.saveAs(stepFile)
    const text = await readFile(stepFile, 'utf8')
    assert.match(text, /^ISO-10303-21;/, 'a STEP Part 21 file')
    const points = [...text.matchAll(/CARTESIAN_POINT\('[^']*',\(([^)]*)\)\)/g)]
      .map(m => m[1].split(',').map(Number))
      .filter(p => p.length === 3 && p.every(Number.isFinite))
    const span = axis => Math.max(...points.map(p => p[axis])) - Math.min(...points.map(p => p[axis]))
    const extents = [span(0), span(1), span(2)]
    budgets.stepExport = { bytes: text.length, points: points.length, extents }
    // Both bodies are 10×6 mm rectangles extruded by 7 mm and 3 mm.
    const near = (value, expected) => Math.abs(value - expected) < 1e-6
    assert.ok(near(extents[0], 10) && near(extents[1], 6), `STEP footprint ${extents}`)
    assert.ok(near(extents[2], 7) || near(extents[2], 3), `STEP height ${extents[2]}`)

    await page.locator('#solid-topbar-slot').locator('details.file-menu > summary').click()
    await page.locator('#solid-topbar-slot').locator('[data-testid="solid-step-input"]').setInputFiles(stepFile)
    await ready()
    await waitBodies('count > value', bodiesNow)
    await page.keyboard.press('Escape')
  })

  // C5: the workbench at 1440×900 in both themes: no page overflow, the Solid region
  // fills the viewport and the selection-state legend uses the `selectionStates` table.
  // C10 in the browser: the radius grip at the manipulator drags and steps the value,
  // Apply commits once, and Undo brings back the body with its edge chain selected.
  await step('fillet radius grip drags, applies and Undo reselects the edge chain', async () => {
    await page.keyboard.press('Escape')
    await solid.locator('polygon[data-body]').first().click({ force: true })
    await page.waitForFunction(() => document.body.innerText.includes('Выбрано: 1'))
    await solid.getByRole('button', { name: 'Рёбра', exact: true }).click()
    const edgeSelect = solid.getByRole('combobox', { name: 'Выбрать ребро', exact: true })
    await page.waitForFunction(() => document.querySelectorAll('[data-topology-edge]').length > 0, null, {
      timeout: 30000,
    })
    const edgeValue = await edgeSelect.locator('option').nth(1).getAttribute('value')
    await edgeSelect.selectOption(edgeValue)
    await command('Fillet 3D')
    const field = solid.getByRole('textbox', { name: 'Размер у манипулятора, мм', exact: true })
    const grip = solid.locator('[data-dimension-grip]')
    await grip.waitFor()
    // The smoke runs with reduced motion: any transition, however short, paints the field at its
    // provisional place for one frame, where a pointer press lands on the pane toolbar instead.
    assert.equal(
      await grip.evaluate(element => getComputedStyle(element.closest('.gizmo-dimension')).transitionDuration),
      '0s',
      'reduced motion places the dimension field without a transition frame',
    )
    await field.fill('0.5 mm')
    await ready()
    const readRadius = async () => Number.parseFloat((await field.inputValue()).replace(',', '.'))
    const startRadius = await readRadius()
    const box = await grip.boundingBox()
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
    await page.mouse.down()
    await page.mouse.move(box.x + box.width / 2 + 60, box.y + box.height / 2, { steps: 6 })
    await page.mouse.up()
    const dragged = await readRadius()
    assert.ok(dragged > startRadius, `dragging the grip grows the radius (${startRadius} -> ${dragged})`)
    assert.equal(Math.round(dragged * 2), dragged * 2, 'the drag snaps to 0.5 mm')
    await grip.focus()
    await page.keyboard.press('ArrowLeft')
    const stepped = await readRadius()
    assert.ok(Math.abs(stepped - (dragged - 0.5)) < 1e-9, `ArrowLeft steps by 0.5 mm (${dragged} -> ${stepped})`)
    // Keep the radius small enough for the 10×6×3 mm box.
    await field.fill('1 mm')
    await ready()
    const before = await operations()
    await solid.getByRole('button', { name: 'Готово · Enter', exact: true }).click()
    await ready()
    await page.waitForFunction(() => !document.querySelector('[data-dimension-grip]'))
    await commitLanded(before)
    const used = delta(await operations(), before)
    budgets.filletGrip = used
    assert.equal(used.historyCommits, BUDGET.historyCommitsPerApply, 'one fillet Apply = one history commit')
    await page.locator('#solid-topbar-slot').getByRole('button', { name: 'Отменить · Ctrl/⌘ Z', exact: true }).click()
    await ready()
    await page
      .waitForFunction(
        value =>
          document.querySelector('[aria-label="Solid — CAD-лепка"] select[aria-label="Выбрать ребро"]')?.value ===
          value,
        edgeValue,
        { timeout: 10000 },
      )
      .catch(async error => {
        const state = await solid.evaluate(region => ({
          edgeValue: region.querySelector('select[aria-label="Выбрать ребро"]')?.value,
          selectedEdges: [...region.querySelectorAll('[data-topology-edge][aria-pressed="true"]')].map(edge =>
            edge.getAttribute('data-topology-edge'),
          ),
          text: region.innerText.slice(-1500),
        }))
        throw new Error(`Undo failed to restore edge ${edgeValue}: ${JSON.stringify(state)}`, { cause: error })
      })
    assert.ok(
      (await solid.locator('[data-topology-edge][aria-pressed="true"]').count()) >= 1,
      'the restored edge chain is highlighted',
    )
    await solid.getByRole('button', { name: 'Тела', exact: true }).click()
    await page.keyboard.press('Escape')
  })
}
