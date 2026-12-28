// C2: Enter and Escape typed inside a dimension field of an open command.
import assert from 'node:assert/strict'
import { solidUi } from './browserSmokeControlModels.mjs'

export async function dimensionFieldKeys({ browser, origin, errors }) {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    reducedMotion: 'reduce',
    locale: 'ru-RU',
  })
  const report = {}
  try {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`dimension keys: ${error.stack ?? error}`))
    const ui = solidUi(page)
    await page.goto(`${origin}/?renderSeam=recording`)
    await ui.solid.waitFor({ timeout: 20000 })
    await ui.ready()
    await ui.edit('rectangle', () => ui.rectangle(0, 0, 20, 20))
    const [sketch] = await ui.names()

    const focused = () =>
      page.evaluate(() => document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.tagName)
    const commands = [
      {
        name: 'Extrude',
        field: 'Высота, мм',
        good: '6 mm',
        open: async () => {
          await ui.pick(sketch)
          await ui.command('Extrude')
          await ui.solid.getByText('Новое', { exact: true }).click()
        },
      },
      {
        name: 'Скруглить 3D',
        field: 'Радиус / размер, мм',
        good: '1 mm',
        open: async () => {
          const body = (await ui.names()).find(name => name !== sketch)
          await ui.pick(body)
          await ui.command('Выбирать рёбра')
          const edge = ui.solid.locator('polyline[data-topology-edge]').first()
          await edge.focus()
          await edge.press('Enter')
          await ui.command('Скруглить 3D')
        },
      },
    ]
    for (const { name, field, good, open } of commands) {
      await page.keyboard.press('Escape')
      await open()
      const input = ui.solid.getByLabel(field, { exact: true }).first()
      const apply = ui.solid.getByRole('button', { name: 'Готово · Enter', exact: true })
      const before = await ui.commits()
      const clipped = await ui.solid
        .locator('.operation-card')
        .first()
        .evaluate(card => {
          const edge = card.getBoundingClientRect().right
          return [...card.querySelectorAll('input, select, button')]
            .filter(control => control.checkVisibility() && control.getBoundingClientRect().right > edge + 1)
            .map(control => control.getAttribute('aria-label') ?? control.textContent.trim())
        })
      assert.deepEqual(clipped, [], `${name}: every control fits the panel`)
      for (const bad of ['abc', '0']) {
        await input.fill(bad)
        await input.press('Enter')
        await page.waitForTimeout(400)
        // The kernel refuses "0" in its preview, so the mark takes as long as the answer.
        for (let i = 0; i < 100 && (await input.getAttribute('aria-invalid')) !== 'true'; i++) {
          await page.waitForTimeout(100)
        }
        assert.equal(await ui.commits(), before, `${name}: Enter on "${bad}" commits nothing`)
        assert.equal(await input.inputValue(), bad, `${name}: "${bad}" stays for correction`)
        assert.equal(await input.getAttribute('aria-invalid'), 'true', `${name}: "${bad}" is marked`)
        assert.equal(await focused(), field, `${name}: focus stays in the field after "${bad}"`)
      }
      await input.press('Escape')
      await apply.waitFor({ state: 'detached' })
      assert.equal(await ui.commits(), before, `${name}: Escape from the field cancels without a commit`)

      await open()
      await ui.edit(`${name} with Enter`, async () => {
        await input.fill(good)
        await input.press('Enter')
      })
      await page.waitForTimeout(300)
      report[name] = { commits: (await ui.commits()) - before, focus: await focused() }
      assert.equal(report[name].commits, 1, `${name}: one Enter is one commit`)
    }
    return report
  } finally {
    await context.close()
  }
}
