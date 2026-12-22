// C2: two tabs of one project. The stale tab is warned, never overwrites, and keeps its edits as a copy.
import assert from 'node:assert/strict'
import { solidUi } from './browserSmokeControlModels.mjs'

export async function twoTabConflict({ browser, origin, errors }) {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    reducedMotion: 'reduce',
    locale: 'ru-RU',
  })
  const open = async name => {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`${name}: ${error.stack ?? error}`))
    const ui = solidUi(page)
    await page.goto(`${origin}/?renderSeam=recording`)
    await ui.solid.waitFor({ timeout: 20000 })
    await ui.ready()
    return { page, ui, warning: page.getByText('Документ изменён в другой вкладке', { exact: false }).first() }
  }
  try {
    const first = await open('first tab')
    const second = await open('second tab')
    await first.page.bringToFront()
    await first.ui.edit('rectangle in the first tab', () => first.ui.rectangle(0, 0, 10, 10))

    await second.page.bringToFront()
    await second.warning.waitFor({ timeout: 15000 })
    await second.ui.edit('circle in the stale tab', () => second.ui.circle(0, 0, 5))

    await first.page.bringToFront()
    await first.page.keyboard.press('Escape')
    await first.ui.edit('one more rectangle', () => first.ui.rectangle(30, 0, 10, 10))
    assert.equal(await first.warning.isVisible(), false, 'the saving tab sees no conflict')
    assert.equal((await second.ui.names()).length, 1, 'the stale tab keeps its own model on screen')

    const fresh = await open('fresh tab')
    await assert.doesNotReject(
      fresh.page.waitForFunction(() => document.querySelectorAll('li.object-row').length === 2, null, {
        timeout: 15000,
      }),
      'the saved document is the one of the first tab',
    )
    await fresh.page.locator('#solid-topbar-slot details.file-menu > summary').click()
    await fresh.page.getByRole('button', { name: /Конфликтные копии/ }).click()
    const copies = fresh.page.getByRole('dialog')
    // The stale tab's own drawing is offered as a copy and can replace the saved document.
    const restore = copies.getByRole('button', { name: 'Восстановить', exact: true })
    await restore.first().waitFor({ timeout: 15000 })
    const offered = await restore.count()
    await restore.first().click()
    await fresh.page.waitForFunction(() => document.querySelectorAll('li.object-row').length === 1, null, {
      timeout: 15000,
    })
    return { offered, restored: await fresh.ui.names() }
  } finally {
    await context.close()
  }
}
