// P7: Scene and Inspect in one panel, and one bounded voice for all status regions of the page.
import assert from 'node:assert/strict'

const PAIR = 'Сцена и инспектор вместе'

/** Boxes of the open tab panels with the names of their tabs. */
const openPanels = page =>
  page.locator('#cad-sidebar [role=tabpanel]').evaluateAll(panels =>
    panels.map(panel => {
      const { x, y, right, bottom } = panel.getBoundingClientRect()
      const tab = document.getElementById(panel.getAttribute('aria-labelledby'))
      const linked = tab?.getAttribute('aria-controls') === panel.id && tab.getAttribute('aria-selected') === 'true'
      return { name: linked ? tab.getAttribute('aria-label') : null, x, y, right, bottom }
    }),
  )

/** Opens the Source workspace and shows both panels in a wide and in a narrow viewport; `audit` checks each state. */
export async function checkPanelPair(page, audit) {
  const size = page.viewportSize()
  await page.getByRole('button', { name: 'Исходный код', exact: true }).click()
  await page.locator('#cad-sidebar').waitFor()
  await page.setViewportSize({ width: 1760, height: 900 })
  const pair = page.getByRole('button', { name: PAIR, exact: true })
  await pair.click()
  const wide = await openPanels(page)
  assert.deepEqual(
    wide.map(({ name }) => name),
    ['Сцена', 'Инспектор'],
    'each panel belongs to its selected tab',
  )
  assert.ok(wide[0].right <= wide[1].x + 1 && wide[0].y === wide[1].y, 'a wide viewport shows them side by side')
  const toolbar = await page.locator('.viewer-toolbar').boundingBox()
  assert.ok(toolbar.x + toolbar.width <= wide[0].x, 'the toolbar keeps clear of both')
  const bar = await page.locator('.statusbar').boundingBox()
  assert.equal(bar.y + bar.height, 900, 'the status bar stays at the bottom of the window')
  await audit('Source, Scene beside Inspect')

  await page.setViewportSize({ width: 1440, height: 900 })
  await page.waitForFunction(() => document.querySelector('.dock-body.dock-rows'))
  const narrow = await openPanels(page)
  assert.ok(narrow[0].bottom <= narrow[1].y + 1 && narrow[0].x === narrow[1].x, 'a narrower one stacks them')
  await audit('Source, Scene above Inspect')

  await page.getByRole('tab', { name: 'Параметры', exact: true }).click()
  assert.deepEqual(
    (await openPanels(page)).map(({ name }) => name),
    ['Параметры'],
    'another tab stands alone',
  )
  await pair.click()
  assert.equal((await openPanels(page)).length, 2, 'the button brings both back')
  await pair.click()
  assert.deepEqual(
    (await openPanels(page)).map(({ name }) => name),
    ['Сцена'],
    'pressed again, it leaves one',
  )
  await page.setViewportSize(size)
}

/** Forty quick changes of a counter are read once, and no other region of the page speaks on its own. */
export async function checkOneVoice(page) {
  const { heard, loud } = await page.evaluate(async () => {
    const voice = document.querySelector('[data-live-voice]')
    const wait = ms => new Promise(resolve => setTimeout(resolve, ms))
    const heard = []
    const observer = new MutationObserver(() => {
      if (voice.textContent.trim()) heard.push(voice.textContent.trim())
    })
    observer.observe(voice, { childList: true, characterData: true, subtree: true })
    const status = document.createElement('span')
    status.setAttribute('role', 'status')
    voice.parentElement.append(status)
    for (let done = 1; done <= 40; done++) {
      status.textContent = `Проверено граней: ${done} из 40`
      await wait(20)
    }
    await wait(2500)
    observer.disconnect()
    status.remove()
    const loud = [...voice.parentElement.querySelectorAll('[role=status],[aria-live=polite]')]
      .filter(region => region !== voice && !region.closest('dialog,[aria-modal=true],.cm-editor'))
      .filter(region => region.getAttribute('aria-live') !== 'off')
    return { heard, loud: loud.map(region => region.outerHTML.slice(0, 120)) }
  })
  const counter = heard.filter(text => text.includes('Проверено граней'))
  assert.equal(counter.length, 1, `the counter is read once: ${JSON.stringify(heard)}`)
  assert.match(counter[0], /Проверено граней: 40 из 40/)
  assert.deepEqual(loud, [], 'every status region speaks through the one voice')
}
