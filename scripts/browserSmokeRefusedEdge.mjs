// C4: a chamfer that does not fit is explained in the interface language and marks its edge.
import assert from 'node:assert/strict'
import { solidUi } from './browserSmokeControlModels.mjs'

export async function refusedChamferMarksItsEdge({ browser, origin, errors }) {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    locale: 'ru-RU',
    reducedMotion: 'reduce',
  })
  try {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`refused edge: ${error.stack ?? error}`))
    await page.goto(`${origin}/?renderSeam=recording`)
    const ui = solidUi(page)
    await ui.solid.waitFor()
    await ui.ready()
    await ui.edit('rectangle', () => ui.rectangle(0, 0, 20, 30))
    await page.keyboard.press('Escape')
    await ui.pick('Эскиз 1')
    await ui.edit('extrude', () => ui.extrude(2))
    await page.keyboard.press('Escape')
    await ui.pick('Эскиз 1 · 3D')
    await ui.solid.getByRole('button', { name: 'Рёбра', exact: true }).first().click()
    const edges = ui.solid.getByRole('combobox', { name: 'Выбрать ребро', exact: true })
    await edges.locator('option').nth(1).waitFor({ state: 'attached' })
    await edges.selectOption({ index: 1 })
    await ui.command('Фаска')
    const card = ui.solid.locator('.operation-card')
    const size = card.locator('input').first()
    await size.fill('50 mm')
    await card
      .getByText(/Размер сопряжения не помещается/)
      .first()
      .waitFor({ timeout: 15000 })
    assert.doesNotMatch(await card.innerText(), /refused/i)
    const refused = ui.solid.locator('[data-topology-edge][data-refused]')
    assert.equal(await refused.count(), 1)
    assert.ok(await refused.getAttribute('stroke-dasharray'), 'the mark does not rely on color alone')
    // A size that fits clears the mark.
    await size.fill('0,5 mm')
    await refused.waitFor({ state: 'detached', timeout: 15000 })
    return { marked: 1 }
  } finally {
    await context.close()
  }
}
