import assert from 'node:assert/strict'
import {readFile,writeFile} from 'node:fs/promises'
import {loadQualificationPlaywrightPackage} from './qualificationPlaywrightPackage.mjs'

const [url, output] = process.argv.slice(2)
const kinds = ['box','wedge','cylinder','frustum','tube','cone','sphere','torus']
const {playwright} = await loadQualificationPlaywrightPackage()
const browser = await playwright.chromium.launch()
const samples = []
const restored = []
try {
  for (const mode of ['mouse','keyboard']) {
    const page = await browser.newPage({viewport:{width:1440,height:1100}})
    await page.addInitScript(() => {
      const NativeWorker = Worker
      window.Worker = class extends NativeWorker {
        constructor(...args) {
          super(...args)
          this.addEventListener('message', event => {
            const row = window.primitiveTiming
            if (row && event.data?.kind === 'primitive' && event.data.id === row.request) {
              row.reply = performance.now()
              row.ok = event.data.ok
            }
          }, true)
        }
        postMessage(message,...args) {
          if (message?.job?.kind === 'primitive') {
            const row = window.primitiveTiming
            Object.assign(row,{sent:performance.now(), request:message.id,
              kind:message.job.options.kind, body:message.job.options.id})
          }
          return super.postMessage(message,...args)
        }
      }
      const start = event => {
        const row = window.primitiveTiming
        if (!row || row.start !== undefined) return
        if (event.type === 'keydown' && event.key !== 'Enter') return
        row.start = performance.now()
      }
      window.addEventListener('keydown',start,true)
      window.addEventListener('click',start,true)
      new MutationObserver(() => {
        const row = window.primitiveTiming
        if (row?.reply && !row.scene && document.querySelector('[data-body-overlay="'+row.body+'"]')) {
          row.scene = performance.now()
        }
      }).observe(document,{subtree:true,childList:true,attributes:true})
    })
    await page.goto(url)
    await page.getByRole('region',{name:'Solid — CAD-лепка',exact:true}).waitFor()
    const commands = page.getByRole('button',{name:'Команды',exact:true})
    for (const kind of kinds) {
      console.log(mode,kind)
      if(mode==='keyboard' && kind===kinds[0]){
        for(let i=0;i<250 && !await commands.evaluate(e=>e===document.activeElement);i++) await page.keyboard.press('Tab')
        assert(await commands.evaluate(e=>e===document.activeElement))
        await page.keyboard.press('Enter')
      }else if(mode==='keyboard') await page.keyboard.press('ControlOrMeta+k')
      else await commands.click()
      const search = page.getByRole('combobox',{name:'Search commands / Поиск команд'})
      if(mode==='keyboard'){
        await page.waitForFunction(()=>document.activeElement?.getAttribute('role')==='combobox')
        await page.keyboard.type(kind)
      }else await search.fill(kind)
      const option = page.locator('[data-command-id="add-'+kind+'"]')
      await option.waitFor()
      await page.evaluate(()=>{window.primitiveTiming={}})
      if (mode==='mouse') await option.click()
      else {
        assert.equal(await option.getAttribute('aria-selected'),'true')
        await page.keyboard.press('Enter')
      }
      await page.waitForFunction(()=>window.primitiveTiming?.scene)
      const r=await page.evaluate(()=>window.primitiveTiming)
      assert(r.ok && r.kind===kind && r.start<=r.sent && r.sent<=r.reply && r.reply<=r.scene)
      samples.push({mode,kind,body:r.body,uiDispatchMs:r.sent-r.start,workerRoundTripMs:r.reply-r.sent,
        replyToSceneMs:r.scene-r.reply,totalMs:r.scene-r.start})
    }
    const solid=page.getByRole('region',{name:'Solid — CAD-лепка',exact:true})
    async function snapshot(){
      await solid.getByRole('status',{name:'Сохранено в браузере',exact:true}).waitFor()
      const menu=solid.locator('summary[title="Файл"]')
      await menu.click()
      const item=page.waitForEvent('download')
      await solid.getByRole('button',{name:'Скачать проект JSON',exact:true}).click()
      return JSON.parse(await readFile(await (await item).path(),'utf8'))
    }
    const before=await snapshot()
    const ids=samples.filter(row=>row.mode===mode).map(row=>row.body)
    assert.equal(new Set(ids).size,kinds.length)
    assert(ids.every(id=>before.bodies.some(body=>body.id===id && body.mesh.positions.length>0)))
    await page.reload()
    assert.deepEqual(await snapshot(),before)
    restored.push({mode,bodyIds:ids,documentEqual:true})
    await page.close()
  }
  await writeFile(output,JSON.stringify({browser:browser.version(),url,samples,restored},null,2)+'\n')
  console.log(samples.map(r=>[r.mode,r.kind,Math.round(r.totalMs)]))
} finally {await browser.close()}
