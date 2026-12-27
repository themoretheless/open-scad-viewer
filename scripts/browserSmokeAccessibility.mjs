// P7: axe-core WCAG 2.1 A/AA audit of the opened workbenches, menus and dialogs in both themes, and P5: their look.
import assert from 'node:assert/strict'
import { compareSurface } from './browserSmokeVisual.mjs'
import { solidUi } from './browserSmokeControlModels.mjs'
import { checkOneVoice, checkPanelPair } from './browserSmokeSourcePanels.mjs'

const TAGS = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa']

/** axe-core violations of the whole document as plain data; the page must already hold axe. */
export const axeViolations = page =>
  page.evaluate(async values => {
    const result = await window.axe.run(document, {
      runOnly: { type: 'tag', values },
      resultTypes: ['violations'],
    })
    return result.violations.map(violation => ({
      id: violation.id,
      impact: violation.impact,
      nodes: violation.nodes.map(node => node.target.join(' ')),
    }))
  }, TAGS)

export async function auditOpenedSurfaces({ browser, origin, axeRoute, errors, directory, updateBaseline }) {
  const found = {}
  const audited = []
  const visual = []
  const changed = []
  for (const colorScheme of ['light', 'dark']) {
    const context = await browser.newContext({
      viewport: { width: 1440, height: 900 },
      colorScheme,
      reducedMotion: 'reduce',
      locale: 'ru-RU',
    })
    try {
      const page = await context.newPage()
      page.on('pageerror', error => errors.push(`accessibility ${colorScheme}: ${error.stack ?? error}`))
      await page.goto(`${origin}/?renderSeam=recording`)
      const ui = solidUi(page)
      await ui.solid.waitFor({ timeout: 20000 })
      await ui.ready()
      await page.waitForFunction(next => document.documentElement.dataset.theme === next, colorScheme)
      await page.addScriptTag({ url: axeRoute })
      // F6 walks the regions forwards, Shift+F6 back; the last one leaves the key to the browser.
      const region = () =>
        page.evaluate(
          () => document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.textContent?.trim(),
        )
      const walk = async (key, count) => {
        const names = []
        for (let i = 0; i < count; i++) {
          await page.keyboard.press(key)
          names.push(await region())
        }
        return names
      }
      const forward = await walk('F6', 5)
      assert.deepEqual(
        forward.slice(2),
        ['Холст эскизов 2D', 'Холст тел 3D', 'Сцена'],
        'F6 reaches both canvases and the panel',
      )
      assert.deepEqual(await walk('Shift+F6', 4), forward.slice(0, 4).reverse(), 'Shift+F6 walks back')

      const audit = async name => {
        // Colours are measured after transitions, on fonts that have arrived.
        await page.evaluate(async () => {
          await document.fonts.ready
          await Promise.all(document.getAnimations().map(animation => animation.finished.catch(() => {})))
        })
        const violations = await axeViolations(page)
        audited.push(`${colorScheme}: ${name}`)
        if (violations.length) found[`${colorScheme}: ${name}`] = violations
      }
      // Panels and dialogs only: canvases carry timings and depend on the renderer.
      const look = async (name, surface) => {
        const options = { page, surface, name: `${name}-${colorScheme}`, directory, updateBaseline }
        await compareSurface(options).then(
          result => visual.push(result),
          error => changed.push(String(error.message)),
        )
      }
      await ui.edit('rectangle', () => ui.rectangle(0, 0, 10, 6))
      const [sketch] = await ui.names()
      await page.keyboard.press('Escape')
      await ui.pick(sketch)
      await ui.edit('extrude', () => ui.extrude(4))
      await page.keyboard.press('Escape')
      for (const tab of ['Свойства', 'Сцена']) {
        await ui.tab(tab)
        await audit(`Solid, ${tab}`)
      }
      await look('solid-scene', page.locator('.side-dock'))
      await ui.pick(sketch)
      await ui.command('Extrude')
      await audit('Solid, open command')
      await look('solid-extrude', page.locator('.operation-card'))
      await page.keyboard.press('Escape')

      await page.getByRole('button', { name: 'Команды ⌘K', exact: true }).click()
      await audit('command palette')
      await page.keyboard.press('Escape')
      await page.keyboard.press('Escape')

      const menus = page.locator('details.menu')
      for (let i = 0; i < (await menus.count()); i++) {
        const summary = menus.nth(i).locator('summary')
        // The viewer toolbar lies inert under the open workbench.
        if (await summary.evaluate(element => !!element.closest('[inert]') || !element.checkVisibility())) continue
        const label = (await summary.getAttribute('aria-label')) ?? (await summary.innerText()).trim()
        await summary.click()
        await audit(`menu ${label}`)
        await page.keyboard.press('Escape')
        assert.equal(await menus.nth(i).getAttribute('open'), null, `Escape closes the menu ${label}`)
      }

      for (const [name, shot] of [
        [/SK.DIS · Вороной/, 'skadis-dialog'],
        [/^Генераторы/, 'generators-dialog'],
      ]) {
        await page.getByRole('button', { name }).first().click()
        const dialog = page.locator('dialog[open], [role=dialog][aria-modal=true]').first()
        await dialog.waitFor()
        await audit(`dialog ${name.source}`)
        assert.ok(
          await dialog.evaluate(element => element.scrollWidth <= element.clientWidth),
          `the dialog ${name.source} fits its width`,
        )
        await look(shot, dialog)
        await page.keyboard.press('Escape')
        await dialog.waitFor({ state: 'hidden' })
      }

      await page
        .getByRole('tab', { name: 'Mesh', exact: true })
        .or(page.getByRole('button', { name: 'Mesh', exact: true }))
        .first()
        .click()
      await page.waitForFunction(() => !document.querySelector('[aria-label="Solid — CAD-лепка"]')?.checkVisibility())
      await audit('Mesh')
      await checkPanelPair(page, audit)
      await checkOneVoice(page)
    } finally {
      await context.close()
    }
  }
  assert.deepEqual(found, {}, `axe-core violations:\n${JSON.stringify(found, null, 2)}`)
  assert.deepEqual(changed, [], 'visual fixtures')
  return { audited, visual }
}
