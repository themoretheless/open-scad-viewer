// C2: every viewer command of the palette is checked by its effect on the camera and the renderer.
import assert from 'node:assert/strict'

const HALF_PI = Math.PI / 2
/** Where each standard view must stand: yaw 0 looks along +Y from the front, pitch raises the eye. */
const VIEWS = {
  Спереди: { yaw: 0, pitch: 0 },
  Сзади: { yaw: Math.PI, pitch: 0 },
  Справа: { yaw: HALF_PI, pitch: 0 },
  Слева: { yaw: -HALF_PI, pitch: 0 },
  Сверху: { pitch: HALF_PI },
  Снизу: { pitch: -HALF_PI },
}
const turn = angle => Math.abs(Math.atan2(Math.sin(angle), Math.cos(angle)))

export async function viewerCommandEffects({ browser, origin, errors }) {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    reducedMotion: 'reduce',
    locale: 'ru-RU',
  })
  try {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`viewer commands: ${error.stack ?? error}`))
    await page.goto(`${origin}/?renderSeam=recording`)
    await page.getByRole('button', { name: 'Исходный код', exact: true }).click()
    await page.waitForFunction(() => window.__osvTest.viewport()?.meshCount > 0, null, { timeout: 30000 })
    const state = () => page.evaluate(() => window.__osvTest.viewport())
    const run = async name => {
      const before = await state()
      await page.getByRole('button', { name: 'Команды ⌘K', exact: true }).click()
      const search = page.locator('input[role=combobox]')
      await search.waitFor()
      await search.fill(name)
      await page.locator('[role=option]', { hasText: name }).first().waitFor()
      await search.press('Enter')
      await search.waitFor({ state: 'detached' })
      await page.waitForTimeout(150)
      return { before, after: await state() }
    }
    const calls = ({ before, after }, method) => (after.calls[method] ?? 0) - (before.calls[method] ?? 0)

    /** The frame draws exactly what the display level plan allows, whatever the camera did. */
    const levelsFollowPlan = async when => assert.deepEqual((await state()).levels.problems, [], `${when}: levels`)
    await levelsFollowPlan('first frame')
    const home = (await state()).camera
    const checked = []
    for (const [name, expected] of Object.entries(VIEWS)) {
      const { camera } = (await run(name)).after
      for (const [axis, value] of Object.entries(expected))
        assert.ok(turn(camera[axis] - value) < 0.02, `${name}: ${axis} ${camera[axis]} ≠ ${value}`)
      await levelsFollowPlan(name)
      checked.push(name)
    }
    const iso = (await run('Изометрия')).after.camera
    assert.ok(
      turn(iso.yaw - home.yaw) < 0.01 && turn(iso.pitch - home.pitch) < 0.01,
      'Изометрия returns the start view',
    )
    const previous = (await run('Предыдущий вид')).after.camera
    assert.ok(turn(previous.pitch + HALF_PI) < 0.02, 'Предыдущий вид returns to the bottom view')
    // The recording renderer does not compute framing, so the call itself is the effect.
    assert.ok(calls(await run('Вписать'), 'fitView') > 0, 'Вписать reaches the renderer')

    // The entry names the projection it switches to; standard views leave an orthographic camera.
    for (const [name, projection] of [
      ['Перспектива', 'perspective'],
      ['Ортографическая', 'orthographic'],
    ])
      assert.equal((await run(name)).after.camera.projection, projection, `${name} sets the projection`)
    const grid = await run('Сетка')
    assert.equal(grid.after.gridVisible, !grid.before.gridVisible, 'Сетка toggles the grid')
    for (const [name, mode] of [
      ['Рёбра', 'edges'],
      ['Рентген', 'xray'],
      ['Заливка', 'shaded'],
    ])
      assert.equal((await run(name)).after.displayMode, mode, `${name} sets the display mode`)
    for (const name of ['Phong', 'PBR', 'Matcap', 'Toon', 'Unlit'])
      assert.ok(calls(await run(`Затенение: ${name}`), 'setDefaultShadingModel') > 0, `${name} reaches the renderer`)
    for (const name of ['тёмный контраст', 'светлая', 'стандартная'])
      assert.ok(calls(await run(`Тема рендера: ${name}`), 'setTheme') > 0, `theme ${name} reaches the renderer`)
    assert.ok(calls(await run('Плоскость сканирования'), 'setSection') > 0, 'the section reaches the renderer')
    const measure = await run('Измерить расстояние')
    assert.equal(calls(measure, 'setMeasureMode'), 1, 'measuring starts')
    const again = await run('Измерить расстояние')
    assert.equal(calls(again, 'setMeasureMode'), 1, 'the same command stops measuring')
    return checked.length + 19
  } finally {
    await context.close()
  }
}
