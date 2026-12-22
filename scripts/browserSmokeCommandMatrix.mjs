// C2: every enabled Solid palette command runs in a real browser without a page error,
// and Escape always leads back to an idle workbench.
import assert from 'node:assert/strict'
import { solidUi } from './browserSmokeControlModels.mjs'

const OPTIONS = '[role=option]:not([aria-disabled=true])'

/** `selections`: any of `sketch`, `body` and `both`; all three take about five minutes. */
export async function solidCommandMatrix({ browser, origin, selections = ['sketch', 'body', 'both'] }) {
  const failures = []
  const ran = {}
  let current = ''
  let context
  const open = async storageState => {
    await context?.close()
    context = await browser.newContext({
      viewport: { width: 1440, height: 900 },
      reducedMotion: 'reduce',
      locale: 'ru-RU',
      ...(storageState ? { storageState } : {}),
    })
    const page = await context.newPage()
    page.on('pageerror', error => failures.push(`${current}: ${error.message}`))
    page.on('filechooser', () => {})
    page.on('download', download => void download.cancel().catch(() => {}))
    const ui = solidUi(page)
    await page.goto(`${origin}/?renderSeam=recording`)
    await ui.solid.waitFor({ timeout: 20000 })
    await ui.ready()
    const search = page.getByRole('combobox', { name: 'Search commands / Поиск команд' })
    const openPalette = async () => {
      await page.getByRole('button', { name: 'Команды ⌘K', exact: true }).click()
      await search.waitFor()
    }
    return {
      page,
      ui,
      search,
      openPalette,
      /** Names of the enabled commands for the current selection. */
      async listed() {
        await openPalette()
        const names = await page.locator(OPTIONS).evaluateAll(items => items.map(item => item.textContent.trim()))
        await page.keyboard.press('Escape')
        await search.waitFor({ state: 'detached' })
        return names
      },
    }
  }
  try {
    let tab = await open()
    await tab.ui.edit('rectangle', () => tab.ui.rectangle(0, 0, 20, 20))
    const [sketch] = await tab.ui.names()
    await tab.page.keyboard.press('Escape')
    await tab.ui.pick(sketch)
    await tab.ui.edit('extrude', () => tab.ui.extrude(10))
    await tab.page.keyboard.press('Escape')
    const body = (await tab.ui.names()).find(name => name !== sketch)
    await tab.page
      .locator('#solid-topbar-slot')
      .getByRole('status', { name: 'Сохранено в браузере', exact: true })
      .waitFor()
    const saved = await context.storageState({ indexedDB: true })

    const picks = { sketch: [sketch], body: [body], both: [sketch, body] }
    for (const selection of selections) {
      const names = picks[selection]
      tab = await open(saved)
      await tab.ui.pick(...names)
      const options = await tab.listed()
      ran[selection] = options.length
      for (const [i, name] of options.entries()) {
        current = `${selection} / ${name}`
        const commits = await tab.ui.commits()
        await tab.openPalette()
        await tab.page.locator(OPTIONS).nth(i).click()
        await tab.search.waitFor({ state: 'detached' })
        await tab.page.waitForTimeout(80)
        for (let k = 0; k < 3; k++) await tab.page.keyboard.press('Escape')
        // The NURBS card is the inspector of a selected curve, not an open command.
        const stuck = await tab.page
          .locator('.operation-card:not(.nurbs-card), [role=dialog][aria-modal=true], dialog[open]')
          .evaluateAll(items =>
            items.filter(item => item.checkVisibility()).map(item => item.className || item.tagName),
          )
        if (stuck.length) failures.push(`${current}: Escape leaves ${stuck}`)
        const clean = async () => {
          if (stuck.length || (await tab.ui.commits()) !== commits) return false
          await tab.ui.ready()
          const rows = await tab.ui.names()
          if (rows.length !== 2 || !names.every(row => rows.includes(row))) return false
          await tab.page.keyboard.press('Escape')
          await tab.ui.pick(...names)
          return JSON.stringify(await tab.listed()) === JSON.stringify(options)
        }
        if (!(await clean().catch(() => false))) {
          tab = await open(saved)
          await tab.ui.pick(...names)
          const again = await tab.listed()
          assert.deepEqual(again, options, `${current}: the saved scene offers the same commands`)
        }
      }
    }
    assert.deepEqual(failures, [], `command failures:\n${failures.join('\n')}`)
    return ran
  } catch (error) {
    error.message = `${current}: ${error.message}\nran ${JSON.stringify(ran)}\n${failures.join('\n')}`
    throw error
  } finally {
    await context?.close()
  }
}
