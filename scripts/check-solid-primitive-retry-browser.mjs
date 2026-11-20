import assert from 'node:assert/strict'
import { readFile, writeFile } from 'node:fs/promises'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'

const [url, output] = process.argv.slice(2)
const { playwright } = await loadQualificationPlaywrightPackage()
const browser = await playwright.chromium.launch()
const results = []
const cancelRace = process.argv.includes('--cancel-race')
const keyboard = process.argv.includes('--keyboard')
try {
  const page = await browser.newPage({ acceptDownloads: true, viewport: {width:1440,height:1100} })
  await page.addInitScript(() => {
    const NativeWorker = window.Worker
    window.attemptedPrimitives = []
    window.Worker = class extends NativeWorker {
      terminate() {
        if (this.heldSlot) {
          window.terminatedPrimitives ??= []
          window.terminatedPrimitives.push(this.heldSlot)
        }
        return super.terminate()
      }
      postMessage(message, ...args) {
        if (message?.job?.kind === 'primitive') {
          window.attemptedPrimitives.push(message.job.options.kind)
          if (window.holdPrimitiveReply) {
            const slot = window.holdPrimitiveReply
            window.holdPrimitiveReply = null
            const callback = this.onmessage
            this.onmessage = event => {
              if (event.data.id !== message.id || !event.data.ok) return callback.call(this,event)
              window.heldPrimitives ??= {}
              window.heldPrimitives[slot] = {
                body:message.job.options.id, deliver:() => callback.call(this,event),
              }
            }
            this.heldSlot = slot
          }
          if (window.failNextPrimitive) {
            window.failNextPrimitive = false
            queueMicrotask(() => this.dispatchEvent(new MessageEvent('message', { data: {
              version: message.version, id: message.id, kind: 'primitive', ok: false,
              error: { name: 'Error', code: 'CAD_TRANSPORT', message: 'injected transfer failure' },
            } })))
            return
          }
        }
        return super.postMessage(message, ...args)
      }
    }
  })
  await page.goto(url)
  const solid = page.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
  const menu = solid.locator('summary[title="Файл"]')
  async function document() {
    await menu.click()
    const pending = page.waitForEvent('download')
    await solid.getByRole('button', { name: 'Скачать проект JSON', exact: true }).click()
    const result = JSON.parse(await readFile(await (await pending).path(), 'utf8'))
    if (await menu.evaluate(el => el.parentElement.open)) await menu.click()
    return result
  }
  async function activate(kind) {
    const search = page.getByRole('combobox', { name: 'Search commands / Поиск команд' })
    if (keyboard) {
      await page.keyboard.press('ControlOrMeta+k')
      await page.waitForFunction(() => document.activeElement?.getAttribute('role') === 'combobox')
      await page.keyboard.type(kind)
    } else {
      await page.getByRole('button', { name: 'Команды', exact: true }).click()
      await search.fill(kind)
    }
    const command = page.locator('[data-command-id="add-'+kind+'"]')
    if (keyboard) {
      assert.equal(await command.getAttribute('aria-selected'), 'true')
      await page.keyboard.press('Enter')
    } else await command.click()
  }
  let before = await document()
  for (const kind of ['box','wedge','cylinder','frustum','tube','cone','sphere','torus']) {
    if (cancelRace) {
      const pending = solid.getByRole('status', { name: 'primitive-build' })
      await page.evaluate(() => {
        window.heldPrimitives = {}
        window.terminatedPrimitives = []
        window.holdPrimitiveReply = 'old'
      })
      await activate(kind)
      await page.waitForFunction(() => window.heldPrimitives.old)
      if (keyboard) await page.keyboard.press('Escape')
      else await pending.getByRole('button',{name:'Esc',exact:true}).click()
      await pending.waitFor({state:'hidden'})
      assert.deepEqual(await page.evaluate(() => window.terminatedPrimitives),['old'])
      assert.deepEqual(await document(),before)
      await page.evaluate(() => { window.holdPrimitiveReply = 'fresh' })
      await activate(kind)
      await page.waitForFunction(() => window.heldPrimitives.fresh)
      const ids = await page.evaluate(async () => {
        const {old,fresh} = window.heldPrimitives
        old.deliver()
        await new Promise(resolve => requestAnimationFrame(resolve))
        return [old.body,fresh.body]
      })
      assert.notEqual(ids[0],ids[1])
      assert.ok(await pending.isVisible())
      assert.equal(await solid.locator('[data-body-overlay="'+ids[0]+'"]').count(),0)
      await page.evaluate(() => window.heldPrimitives.fresh.deliver())
      await pending.waitFor({state:'hidden'})
      const after = await document()
      assert.deepEqual(after.bodies.slice(0,-1),before.bodies)
      assert.equal(after.bodies.at(-1).id,ids[1])
      assert.ok(after.bodies.at(-1).brep)
      assert.deepEqual(await page.evaluate(() => window.attemptedPrimitives.splice(0)),[kind,kind])
      results.push({kind,interaction:keyboard?'keyboard':'mouse',cancelled:ids[0],created:ids[1],lateReplyIgnored:true})
      before = after
      continue
    }
    await page.evaluate(() => { window.failNextPrimitive = true })
    await activate(kind)
    const alert = solid.locator('.error-bar[role="alert"]')
    await alert.waitFor()
    const message = await alert.innerText()
    assert.match(message,/повтор/i)
    assert.doesNotMatch(message,/injected/)
    if (!keyboard) assert.deepEqual(await document(),before)
    const retry = solid.getByRole('button', { name: 'Повторить создание', exact: true })
    const focusBeforeRetry = await page.evaluate(() => [document.activeElement?.tagName,document.activeElement?.getAttribute('aria-label'),document.activeElement?.getAttribute('title')])
    let tabs = 0
    if (keyboard) {
      await retry.waitFor()
      while (tabs < 300 && !await retry.evaluate(el => el === document.activeElement)) {
        await page.keyboard.press('Tab')
        tabs++
      }
      assert.equal(tabs, 0, "Retry should be the immediate keyboard action after failure")
      assert.ok(await retry.evaluate(el => el === document.activeElement))
      await page.keyboard.press('Enter')
    } else await retry.click({ timeout: 3000 })
    await solid.getByRole('status', { name: 'primitive-build' }).waitFor({ state:'hidden' })
    const after = await document()
    assert.deepEqual(after.bodies.slice(0,-1),before.bodies)
    assert.ok(after.bodies.at(-1).brep)
    assert.equal(after.bodies.length,before.bodies.length+1)
    assert.deepEqual(await page.evaluate(() => window.attemptedPrimitives.splice(0)),[kind,kind])
    results.push({kind,message,focusBeforeRetry,interaction:keyboard?'keyboard':'mouse',tabs,body:after.bodies.at(-1).id})
    before = after
  }
  await writeFile(output,JSON.stringify(results,null,2)+'\n')
} finally {
  await browser.close()
}
