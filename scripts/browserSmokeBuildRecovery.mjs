// S2: what the user sees when a build is superseded, cancelled, goes silent or crashes.
import assert from 'node:assert/strict'

/** Long enough to be interrupted on any machine; the result must never appear. Every union is within the limits and
 * unlike the others: a model over a limit is refused at once, and a repeated part is taken from the cache. */
const HEAVY =
  'for (k = [0:59]) intersection() { cube(4, center = true); ' +
  'union() for (i = [0:7]) for (j = [0:7]) rotate(k) translate([i * 3, j * 3, 0]) sphere(r = 2, $fn = 48); }\n'
const WATCHDOG_MS = 30_000
const TEST_WATCHDOG_MS = 1_500

/** Runs in the page: tracks geometry workers and can silence or crash the live one. */
function instrumentWorkers([watchdog, shortened]) {
  const workers = []
  const NativeWorker = window.Worker
  window.Worker = class extends NativeWorker {
    constructor(url, options) {
      super(url, options)
      if (!String(url).includes('geometry.worker')) return
      this.record = { alive: true, muted: window.__workers.muteNext > 0, posted: [] }
      if (this.record.muted) window.__workers.muteNext--
      this.record.crash = message => {
        super.terminate()
        this.dispatchEvent(new ErrorEvent('error', { message }))
      }
      workers.push(this.record)
    }
    postMessage(message, transfer) {
      this.record?.posted.push(message.type)
      super.postMessage(message, transfer)
    }
    addEventListener(type, listener, options) {
      if (type !== 'message' || !this.record) return super.addEventListener(type, listener, options)
      super.addEventListener(type, event => this.record.muted || listener(event), options)
    }
    terminate() {
      if (this.record) this.record.alive = false
      super.terminate()
    }
  }
  window.__workers = { all: workers, muteNext: 0, live: () => workers.filter(worker => worker.alive) }
  const nativeSetTimeout = window.setTimeout
  window.setTimeout = (callback, delay, ...rest) =>
    nativeSetTimeout(callback, delay === watchdog ? shortened : delay, ...rest)
}

export async function buildRecovery({ browser, origin, errors }) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, locale: 'ru-RU' })
  try {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`build recovery: ${error.stack ?? error}`))
    await page.addInitScript(instrumentWorkers, [WATCHDOG_MS, TEST_WATCHDOG_MS])
    await page.goto(`${origin}/?renderSeam=recording`)
    await page.getByRole('button', { name: 'Исходный код', exact: true }).click()
    await page.waitForFunction(() => window.__osvTest.viewport()?.meshCount > 0, null, { timeout: 30000 })

    const type = source => page.locator('.code-editor .cm-content').fill(source)
    const cancel = page.getByRole('button', { name: 'Отменить сборку', exact: true })
    const volume = async size => {
      const text = String(size ** 3).replace(/\B(?=(\d{3})+$)/g, '\\s')
      await page.waitForFunction(pattern => new RegExp(pattern).test(document.body.innerText), `Объём\\s+${text}\\s`, {
        timeout: 20000,
      })
    }
    const workers = () =>
      page.evaluate(() => ({ live: window.__workers.live().length, started: window.__workers.all.length }))
    const startHeavy = async size => {
      await type(HEAVY + `// ${size}\n`)
      await cancel.waitFor()
    }

    // A newer source wins over a running build and only its result is shown.
    await startHeavy(1)
    await type('cube(7);\n')
    await volume(7)
    await cancel.waitFor({ state: 'detached' })
    assert.equal((await workers()).live, 1, 'one worker remains after a superseded build')

    // Cancelling keeps the shown model, and the next edit builds.
    await startHeavy(2)
    await cancel.click()
    await cancel.waitFor({ state: 'detached' })
    await volume(7)
    await type('cube(8);\n')
    await volume(8)
    assert.equal((await workers()).live, 1, 'one worker remains after a cancelled build')

    // A silent worker is replaced once and the same source is built again without the user.
    const beforeSilence = await workers()
    await page.evaluate(() => window.__workers.live().forEach(worker => (worker.muted = true)))
    await type('cube(9);\n')
    await volume(9)
    const afterSilence = await workers()
    assert.equal(afterSilence.started, beforeSilence.started + 1, 'the silent worker is replaced once')
    assert.equal(afterSilence.live, 1, 'the silent worker is terminated')

    // If every replacement is silent as well, the user gets an error instead of an endless build.
    await page.evaluate(() => {
      window.__workers.live().forEach(worker => (worker.muted = true))
      window.__workers.muteNext = Infinity
    })
    await type('cube(10);\n')
    await page.locator('.message.error').filter({ hasText: 'Сборка повторно не ответила' }).waitFor({ timeout: 20000 })
    const gaveUp = await workers()
    assert.equal(gaveUp.live, 0, 'no silent worker is left running')
    await page.evaluate(() => (window.__workers.muteNext = 0))
    await type('cube(11);\n')
    await volume(11)
    await page.locator('.message.error').waitFor({ state: 'detached' })

    // A crash is reported once and the next edit starts a fresh worker.
    await startHeavy(3)
    await page.evaluate(() => window.__workers.live().forEach(worker => worker.crash('memory access out of bounds')))
    await page.locator('.message.error').waitFor()
    const crashed = await page.locator('.message.error').first().innerText()
    assert.match(crashed, /прервано из-за сбоя \(WORKER_CRASHED\)/)
    assert.doesNotMatch(crashed, /memory access/)
    await type('cube(12);\n')
    await volume(12)
    await page.locator('.message.error').waitFor({ state: 'detached' })
    const final = await workers()
    assert.equal(final.live, 1, 'one worker remains after a crash')
    return { workersStarted: final.started, silentAttempts: gaveUp.started - afterSilence.started }
  } finally {
    await context.close()
  }
}
