// S14: a machine profile fills the settings, and the downloaded job prints on the bed, not in it.
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { solidUi } from './browserSmokeControlModels.mjs'

export async function printJobForMachine({ browser, origin, errors }) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, locale: 'ru-RU' })
  try {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`print job: ${error.stack ?? error}`))
    await page.goto(`${origin}/?renderSeam=recording`)
    const ui = solidUi(page)
    await ui.solid.waitFor()
    await ui.ready()
    await ui.edit('rectangle', () => ui.rectangle(0, 0, 20, 20))
    const [sketch] = await ui.names()
    await page.keyboard.press('Escape')
    await ui.pick(sketch)
    await ui.edit('extrude', () => ui.extrude(2))
    await page.keyboard.press('Escape')
    await ui.pick((await ui.names()).find(name => name !== sketch))
    await ui.solid.getByRole('button', { name: 'Производство: G-code / Laser', exact: true }).click()
    const panel = ui.solid.locator('.gcode-panel')
    if (!(await panel.evaluate(element => element.open))) await panel.locator('summary').first().click()

    await panel.getByLabel('Станок', { exact: true }).selectOption('voron-2.4-350')
    assert.equal(await panel.getByLabel('Сопло, °C', { exact: true }).inputValue(), '240')
    await panel.getByRole('button', { name: 'Собрать print job', exact: true }).click()
    const [download] = await Promise.all([
      page.waitForEvent('download'),
      panel
        .getByRole('button', { name: /^Скачать job/ })
        .first()
        .click(),
    ])
    const gcode = await readFile(await download.path(), 'utf8')
    // The machine lifts the nozzle in its own commands around the layers.
    const layers = gcode.slice(gcode.indexOf(';LAYER:0'), gcode.indexOf(';END_GCODE'))
    const moves = [...layers.matchAll(/^G[01] .*$/gm)].map(match => match[0])
    const axis = name => moves.flatMap(move => move.match(new RegExp(`${name}(-?[\\d.]+)`))?.[1] ?? []).map(Number)
    const middle = values => (Math.min(...values) + Math.max(...values)) / 2
    assert.ok(Math.abs(Math.min(...axis('Z')) - 0.2) < 1e-6, `the first layer is at ${Math.min(...axis('Z'))} mm`)
    assert.ok(Math.abs(Math.max(...axis('Z')) - 2) < 1e-6, `the last layer is at ${Math.max(...axis('Z'))} mm`)
    assert.ok(Math.abs(middle(axis('X')) - 175) < 0.5 && Math.abs(middle(axis('Y')) - 175) < 0.5, 'centered on the bed')
    assert.match(gcode, /TARGET=240/)
    const at = text => gcode.indexOf(text)
    assert.ok(at('G28') < at('QUAD_GANTRY_LEVEL') && at('QUAD_GANTRY_LEVEL') < at(';LAYER:0'), 'leveling after homing')
    return { moves: moves.length }
  } finally {
    await context.close()
  }
}
