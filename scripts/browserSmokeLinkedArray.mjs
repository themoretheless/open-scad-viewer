// C14: a live array of 240 bodies. A single copy cannot be edited silently, can be released, and
// the scene survives a reload. The array is applied, released and moved as single history steps.
import assert from 'node:assert/strict'
import { solidUi } from './browserSmokeControlModels.mjs'

const COPIES = 240

export async function linkedArrayEditing({ browser, origin, errors }) {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    locale: 'ru-RU',
    reducedMotion: 'reduce',
  })
  try {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`linked array: ${error.stack ?? error}`))
    await page.goto(`${origin}/?renderSeam=recording`)
    const ui = solidUi(page)
    const { solid } = ui
    await solid.waitFor()
    await ui.ready()
    const pick = async name => {
      await ui.tab('Сцена')
      await page.keyboard.press('Escape')
      await solid.locator(`li.object-row > button[aria-label="${name}"]`).first().click()
    }
    const objects = count =>
      solid
        .getByText(new RegExp(`^Сцена\\s*${count}$`))
        .first()
        .waitFor({ timeout: 30000 })
    const refused = text => solid.getByText(text).first().waitFor({ timeout: 10000 })

    await ui.edit('rectangle', () => ui.rectangle(0, 0, 4, 4))
    await page.keyboard.press('Escape')
    await pick('Эскиз 1')
    await ui.edit('extrude', () => ui.extrude(4))
    const source = 'Эскиз 1 · 3D'
    await pick(source)
    await ui.command('Живой массив')
    await ui.input('Строки', '15')
    await ui.input('Столбцы', '16')
    await ui.input('Шаг X', '6 mm')
    await ui.input('Шаг Y', '6 mm')
    await ui.edit('array', () => solid.getByRole('textbox', { name: 'Шаг Y', exact: true }).press('Enter'))
    await objects(COPIES + 1)

    const copy = `${source} · 5`
    const commits = await ui.commits()
    await pick(copy)
    await page.keyboard.press('Delete')
    await refused(/принадлежит живому массиву/)
    await pick(source)
    await page.keyboard.press('Delete')
    await refused(/остаются связанные экземпляры — 239/)
    assert.equal(await ui.commits(), commits, 'a refused deletion leaves no history step')
    await objects(COPIES + 1)

    await pick(copy)
    await ui.edit('release', () => ui.button('Сделать независимым'))
    await objects(COPIES + 1)
    await pick(copy)
    assert.equal(await solid.getByText(/^Связанный экземпляр/).count(), 0, 'the copy is independent')
    await ui.edit('delete the released copy', () => page.keyboard.press('Delete'))
    await objects(COPIES)
    await pick(`${source} · 6`)
    assert.equal(await solid.getByText(/^Связанный экземпляр/).count(), 1, 'its neighbours stay linked')

    await page.waitForTimeout(1500)
    await page.reload()
    await solid.waitFor()
    await ui.ready()
    await objects(COPIES)
    return { objects: COPIES }
  } finally {
    await context.close()
  }
}
