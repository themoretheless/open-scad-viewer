// C10 on a bracket: two bodies become one, its inner edge gets a G2 transition that grows
// from 1 to 1.5 mm, and the result survives Undo, Redo, a reload and STEP.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import path from 'node:path'
import { solidUi } from './browserSmokeControlModels.mjs'

const HEIGHT = 26
const FROM = 1
const TO = 1.5
const L_AREA = 24 * 6 + 6 * 26

// Area between the corner and the quintic section with setback 1 (poles 1, 1-h, 1-2h on both sides).
function sectionArea() {
  const h = 0.214 * Math.SQRT2
  const x = [1, 1 - h, 1 - 2 * h, 0, 0, 0]
  const y = [...x].reverse()
  const at = (poles, t) => {
    let row = poles
    while (row.length > 1) row = row.slice(1).map((p, i) => row[i] * (1 - t) + p * t)
    return row[0]
  }
  const steps = 4000
  let area = 0
  for (let i = 0; i < steps; i++) {
    const [a, b] = [i / steps, (i + 1) / steps]
    area += (at(x, a) * at(y, b) - at(x, b) * at(y, a)) / 2
  }
  return area
}

export async function bracketTransition({ browser, origin, directory, errors }) {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    locale: 'ru-RU',
    reducedMotion: 'reduce',
    acceptDownloads: true,
  })
  try {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`bracket: ${error.stack ?? error}`))
    await page.goto(`${origin}/?renderSeam=recording`)
    const ui = solidUi(page)
    const topbar = page.locator('#solid-topbar-slot')
    await ui.solid.waitFor()
    await ui.ready()
    const bodies = []
    for (const [x, y, w, d] of [
      [0, -6, 30, 6],
      [0, -6, 6, 26],
    ]) {
      const known = await ui.names()
      await ui.edit('sketch of an arm', () => ui.rectangle(x, y, w, d))
      const sketch = (await ui.names()).find(name => !known.includes(name))
      await page.keyboard.press('Escape')
      await ui.pick(sketch)
      await ui.edit('extrude an arm', () => ui.extrude(HEIGHT))
      await page.keyboard.press('Escape')
      bodies.push((await ui.names()).find(name => !known.includes(name) && name !== sketch))
    }
    await ui.pick(...bodies)
    await ui.edit('join the arms', () => ui.command('Объединить тела'))
    const body = bodies[0]
    const near = (value, expected) => Math.abs(value - expected) < 0.01
    const plain = await ui.mass(body)
    assert.ok(near(plain.volume, L_AREA * HEIGHT), `bracket volume ${plain.volume}`)

    await page.keyboard.press('Escape')
    await ui.pick(body)
    await ui.solid.getByRole('button', { name: 'Рёбра', exact: true }).first().click()
    const edges = ui.solid.getByRole('combobox', { name: 'Выбрать ребро', exact: true })
    await edges.locator('option').nth(1).waitFor({ state: 'attached' })
    // The inner edge stands at X = 6, Y = 0: its picture is an upright line at X / √2.
    const values = await edges.locator('option').evaluateAll(list => list.map(o => o.value).filter(v => v >= 0))
    const picked = ui.solid.locator('polyline[data-topology-edge][aria-pressed=true]')
    let found = false
    for (const value of values) {
      await edges.selectOption(value)
      const points = (await picked.first().getAttribute('points')).split(' ').map(p => p.split(',').map(Number))
      found = points.every(p => Math.abs(p[0] - 6 / Math.SQRT2) < 1e-6)
      // Another upright edge stands behind it, at the far corner of the lower arm.
      found &&= Math.max(...points.map(p => p[1])) > 2.4
      if (found) break
    }
    assert.ok(found, 'the inner edge of the bracket is on the list')
    await ui.command('Скруглить 3D')
    await ui.solid.getByRole('combobox', { name: 'Тип скругления', exact: true }).selectOption('open-rim-g2-body')
    await ui.edit('G2 transition 1 to 1.5 mm', async () => {
      await ui.input('Отступ A, мм', `${FROM} mm`)
      await ui.input('Отступ B, мм', `${TO} mm`)
      await ui.button('Готово · Enter')
    })
    const grown = L_AREA * HEIGHT + (sectionArea() * HEIGHT * (FROM * FROM + FROM * TO + TO * TO)) / 3
    const volumeIs = async (expected, when) => {
      const { volume } = await ui.mass(body)
      assert.ok(near(volume, expected), `${when}: volume ${volume}, expected ${expected}`)
    }
    await volumeIs(grown, 'after the transition')
    await topbar.getByRole('button', { name: 'Отменить · Ctrl/⌘ Z', exact: true }).click()
    await ui.ready()
    await volumeIs(L_AREA * HEIGHT, 'after Undo')
    await topbar.getByRole('button', { name: 'Повторить · Ctrl/⌘ Shift Z', exact: true }).click()
    await ui.ready()
    await volumeIs(grown, 'after Redo')
    await topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
    await page.reload()
    await ui.solid.waitFor({ timeout: 20000 })
    await ui.ready()
    await volumeIs(grown, 'after a reload')

    await page.keyboard.press('Escape')
    await ui.pick(body)
    await topbar.locator('details.file-menu > summary').click()
    const [download] = await Promise.all([
      page.waitForEvent('download', { timeout: 30000 }),
      topbar.getByRole('button', { name: 'STEP выбранного тела · текущая геометрия', exact: true }).click(),
    ])
    const file = path.join(directory, 'bracket-g2.step')
    await download.saveAs(file)
    // scripts/verify-bracket-g2-sections.py measures the whole face in another kernel; here its corners.
    const text = await readFile(file, 'utf8')
    const written = [...text.matchAll(/CARTESIAN_POINT\('[^']*',\(([^)]*)\)\)/g)].map(m => m[1].split(',').map(Number))
    for (const corner of [
      [6 + FROM, 0, 0],
      [6, FROM, 0],
      [6 + TO, 0, HEIGHT],
      [6, TO, HEIGHT],
    ])
      assert.ok(
        written.some(p => p.length === 3 && Math.hypot(...p.map((x, i) => x - corner[i])) < 1e-6),
        `STEP holds the end ${corner} of a contact line`,
      )
    return { volume: grown, stepBytes: text.length }
  } finally {
    await context.close()
  }
}
