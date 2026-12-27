// C2: how long the everyday Solid actions take from the user's key or click to the committed, idle scene.
import assert from 'node:assert/strict'
import { solidUi } from './browserSmokeControlModels.mjs'

const ROUNDS = 12
/** Wide limits: they catch a hang or a lost worker, not a slow shared runner. */
const LIMIT_MS = 5000

export const latencySummary = values => {
  const sorted = [...values].sort((a, b) => a - b)
  const at = q => Math.round(sorted[Math.min(sorted.length - 1, Math.ceil(q * sorted.length) - 1)])
  return { p50: at(0.5), p95: at(0.95), max: at(1) }
}

/** Markdown for the summary page of a CI run: it informs a reviewer and fails nothing. */
export function timingTable({ latencyMs = {}, frameMs }) {
  const rows = Object.entries({ ...latencyMs, ...(frameMs && { 'frame while the camera turns': frameMs }) })
  return [
    '### Browser timings, ms',
    '',
    '| Action | p50 | p95 | max |',
    '| --- | ---: | ---: | ---: |',
    ...rows.map(([name, { p50, p95, max }]) => `| ${name} | ${p50} | ${p95} | ${max} |`),
    '',
  ].join('\n')
}

export async function solidActionLatency({ browser, origin, errors }) {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    reducedMotion: 'reduce',
    locale: 'ru-RU',
  })
  try {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`latency: ${error.stack ?? error}`))
    const ui = solidUi(page)
    await page.goto(`${origin}/?renderSeam=recording`)
    await ui.solid.waitFor({ timeout: 20000 })
    await ui.ready()
    const samples = {}
    // Timed inside the page, so the automation channel does not count.
    const timed = async (name, arm, done) => {
      await page.evaluate(
        ({ done }) => {
          const start = window.__osvTest.operations()
          window.__latency = new Promise(resolve => {
            const begin = () => {
              const from = performance.now()
              const poll = () => {
                const now = window.__osvTest.operations()
                const landed =
                  done === 'commit'
                    ? now.historyCommits > start.historyCommits
                    : now.historyRestores > start.historyRestores
                const busy = [...document.querySelectorAll('[role=status]')].some(
                  status =>
                    ['history-restore', 'primitive-build', 'display-refinement'].includes(
                      status.getAttribute('aria-label'),
                    ) && status.checkVisibility(),
                )
                if (landed && !busy) requestAnimationFrame(() => resolve(performance.now() - from))
                else requestAnimationFrame(poll)
              }
              poll()
            }
            addEventListener('keydown', begin, { once: true, capture: true })
            addEventListener('pointerdown', begin, { once: true, capture: true })
          })
        },
        { done },
      )
      await arm()
      ;(samples[name] ??= []).push(await page.evaluate(() => window.__latency))
      await ui.ready()
    }

    await ui.edit('rectangle', () => ui.rectangle(0, 0, 10, 10))
    const [sketch] = await ui.names()
    for (let round = 0; round < ROUNDS; round++) {
      await page.keyboard.press('Escape')
      await ui.pick(sketch)
      await ui.command('Extrude')
      await ui.solid.getByText('Новое', { exact: true }).click()
      const height = ui.solid.getByLabel('Высота, мм', { exact: true })
      await height.fill(`${5 + round} mm`)
      await timed('extrude: Enter → body', () => height.press('Enter'), 'commit')
      const body = (await ui.names()).find(name => name !== sketch)
      await page.keyboard.press('Escape')
      await ui.pick(body)
      const offset = ui.solid.getByRole('textbox', { name: 'ΔX', exact: true })
      await offset.fill(`${3 + round}`)
      const apply = ui.solid.getByRole('button', { name: 'Применить', exact: true })
      await timed('move: Apply → moved', () => apply.click(), 'commit')
      const undo = page.locator('#solid-topbar-slot').getByRole('button', { name: 'Отменить · Ctrl/⌘ Z', exact: true })
      await timed('undo', () => undo.click(), 'restore')
      await timed('undo', () => undo.click(), 'restore')
    }
    const report = Object.fromEntries(Object.entries(samples).map(([name, values]) => [name, latencySummary(values)]))
    for (const [name, { max }] of Object.entries(report)) assert.ok(max < LIMIT_MS, `${name} took ${max} ms`)
    return report
  } finally {
    await context.close()
  }
}
