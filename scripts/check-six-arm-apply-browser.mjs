import fs from 'node:fs'
import assert from 'node:assert/strict'
import path from 'node:path'
import {loadQualificationPlaywrightPackage} from './qualificationPlaywrightPackage.mjs'
const [url, fixture, requestFile, nativeBody, output]=process.argv.slice(2)
assert(output,'Provide UI URL, document, selection request, native result body and output directory')
fs.mkdirSync(output,{recursive:true})
const {playwright}=await loadQualificationPlaywrightPackage()
const browser=await playwright.chromium.launch({args:['--enable-unsafe-webgpu']});try{
const page=await browser.newPage({viewport:{width:1440,height:1100}});page.setDefaultTimeout(90000);page.on('pageerror',e=>console.log('pageerror',String(e)))
await page.addInitScript(() => {
  const NativeWorker = window.Worker
  window.Worker = class extends NativeWorker {
    constructor(...args) {
      super(...args)
      this.addEventListener('message', event => {
        if (event.data?.kind === 'sixArmCheck' && event.data.ok && window.holdSeamCheck) {
          window.holdSeamCheck=false
          event.stopImmediatePropagation()
          const deliver=this.onmessage
          window.deliverOldSeamCheck=()=>deliver.call(this,event)
          return
        }
        if (event.data?.kind !== 'sixArmBody' || !event.data.ok || !window.holdCorner) return
        window.holdCorner = false
        event.stopImmediatePropagation()
        const deliver = this.onmessage
        window.deliverOldCorner = () => deliver.call(this,event)
      }, true)
    }
    postMessage(request,...args) {
      if (request?.job?.kind === 'sixArmBody' && window.failCorner) {
        window.failCorner = false
        queueMicrotask(() => this.onmessage({data:{version:1,id:request.id,kind:'sixArmBody',
          ok:false,error:{name:'Error',code:'CAD_TRANSPORT',message:'Injected worker failure'}}}))
        return
      }
      if(request?.job?.kind==='sixArmCheck' && window.failSeamTransport){
        window.failSeamTransport=false
        queueMicrotask(()=>this.onmessage({data:{version:1,id:request.id,kind:'sixArmCheck',
          ok:false,error:{name:'Error',code:'CAD_TRANSPORT',message:'G2 transport interrupted'}}}))
        return
      }
      if(request?.job?.kind==='sixArmCheck' && window.damageSeam){
        window.damageSeam=false
        request=structuredClone(request)
        request.job.model.edges[8].curve.controlPoints[3][0]+=0.01
      }
      super.postMessage(request,...args)
    }
  }
})
await page.goto(url)
const s=page.getByRole('region',{name:'Solid — CAD-лепка',exact:true}),menu=s.locator('summary[title="Файл"]')
await menu.click();await s.locator('input[accept=".json,application/json"]').setInputFiles(fixture)
if(await menu.evaluate(e=>e.parentElement.open))await menu.click()
await s.getByRole('tab',{name:'Сцена',exact:true}).click()
await s.getByRole('button',{name:'Six arm stock',exact:true}).click()
await s.getByRole('button',{name:'Рёбра',exact:true}).click()
const ref=JSON.parse(fs.readFileSync(requestFile)),stock=ref.model
for(const [i,a] of ref.arms.entries())await s.locator('[data-topology-edge="'+a.edgeId+'"]').press(i?'Shift+Enter':'Enter')
const panel=s.locator('[data-testid="six-arm-preview"]')
async function fillRadii(){
  for(const a of ref.arms){
    const id=stock.topologyIds.edges.indexOf(a.edgeId)+1
    await panel.getByLabel('Ребро '+id+' · радиус, мм',{exact:true}).fill(String(a.radiusMm))
  }
}
const preview=panel.getByRole('button',{name:'Предпросмотр',exact:true})
const apply=panel.getByRole('button',{name:'Применить',exact:true})
await fillRadii()
await page.evaluate(()=>{window.holdCorner=true})
await preview.click()
await page.waitForFunction(()=>typeof window.deliverOldCorner==='function')
const edge=s.locator('[data-topology-edge="'+ref.arms[5].edgeId+'"]')
await edge.press('Shift+Enter')
await panel.waitFor({state:'hidden'})
await edge.press('Shift+Enter')
await fillRadii()
await page.evaluate(()=>window.deliverOldCorner())
await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(resolve)))
assert.equal(await apply.count(),0)
assert.equal(await s.locator('[data-diagnostic="six-arm-preview"] polyline').count(),0)
await page.evaluate(()=>{window.failCorner=true})
await preview.click()
const retry=panel.getByRole('button',{name:'Повторить',exact:true})
await retry.waitFor()
assert.equal(await apply.count(),0)
await retry.click()
await panel.getByText('Каркас готов',{exact:true}).waitFor()
const lines=s.locator('[data-diagnostic="six-arm-preview"] polyline');console.log('displayed polylines',await lines.count())
assert.equal(await lines.count(),JSON.parse(fs.readFileSync(nativeBody)).edges.length)
const seams=panel.getByRole('combobox',{name:'Показать шов'})
const allLines=await lines.evaluateAll(elements=>elements.map(e=>e.getAttribute('points')))
const options=await seams.locator('option').evaluateAll(elements=>elements.map(e=>e.value))
assert.equal(new Set(options).size,46)
const resultModel=JSON.parse(fs.readFileSync(nativeBody))
const seamIndex=resultModel.topologyIds.edges.indexOf(options[1])
assert(seamIndex>=0)
await seams.selectOption(options[1])
await page.waitForFunction(()=>document.querySelector('[data-diagnostic="six-arm-preview"]')?.querySelectorAll('polyline').length===1)
assert.equal(await lines.first().getAttribute('points'),allLines[seamIndex])
await seams.selectOption('')
await page.waitForFunction(n=>document.querySelector('[data-diagnostic="six-arm-preview"]')?.querySelectorAll('polyline').length===n,allLines.length)
const checkG2=panel.getByRole('button',{name:'Проверить G2',exact:true})
await page.evaluate(()=>{window.damageSeam=true;window.holdSeamCheck=true})
await checkG2.click()
await page.waitForFunction(()=>typeof window.deliverOldSeamCheck==='function',null,{timeout:120000})
await panel.getByRole('button',{name:'Отмена',exact:true}).click()
assert.equal(await lines.count(),0)
assert.equal(await apply.count(),0)
await preview.click()
await panel.getByText('Каркас готов',{exact:true}).waitFor()
await page.evaluate(()=>window.deliverOldSeamCheck())
await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(resolve)))
assert.equal(await lines.count(),allLines.length)
assert.equal(await seams.inputValue(),'')
assert.equal(await panel.getByText(/Ребро 9: проверьте положение/).count(),0)
assert(await apply.isEnabled())
console.log('cancelled G2 fault ignored after new preview')
await page.evaluate(()=>{window.damageSeam=true})
await checkG2.click()
await panel.getByText(/Ребро 9: проверьте положение/).waitFor({timeout:240000})
assert.equal(await seams.inputValue(),resultModel.topologyIds.edges[8])
assert.equal(await lines.count(),1)
assert.equal(await lines.first().getAttribute('points'),allLines[8])
assert.equal(await lines.first().evaluate(e=>e.parentElement.getAttribute('stroke')),'#ff665e')
assert(await apply.isDisabled())
await page.screenshot({path:path.join(output,'g2-seam-fault.png')})
await page.evaluate(()=>{window.failSeamTransport=true})
await checkG2.click()
await panel.getByText('G2 transport interrupted',{exact:false}).waitFor()
assert(await apply.isDisabled())
assert.equal(await seams.inputValue(),resultModel.topologyIds.edges[8])
assert.equal(await lines.count(),1)
assert.equal(await lines.first().getAttribute('points'),allLines[8])
await panel.getByRole('button',{name:'Повторить проверку G2',exact:true}).click()
await panel.getByText('G2 подтверждён на 45 швах',{exact:true}).waitFor({timeout:240000})
assert(await apply.isEnabled())
assert.equal(await lines.first().evaluate(e=>e.parentElement.getAttribute('stroke')),'#77eac5')
await panel.getByRole('button',{name:'Применить',exact:true}).click()
await panel.waitFor({state:'hidden',timeout:15000}).catch(async e=>{console.log((await s.innerText()).slice(-10000));throw e})
await s.getByRole('status',{name:'Сохранено в браузере',exact:true}).waitFor()
async function download(name,file) {
 if(!await menu.evaluate(e=>e.parentElement.open))await menu.click()
 const event=page.waitForEvent('download')
 await s.getByRole('button',{name,exact:true}).click()
 await(await event).saveAs(path.join(output,file))
 if(await menu.evaluate(e=>e.parentElement.open))await menu.click()
}
const model=JSON.parse(fs.readFileSync(nativeBody))
async function check(file,expected){
 await download('Скачать проект JSON',file)
 assert.deepEqual(JSON.parse(fs.readFileSync(path.join(output,file))).bodies[0].brep,expected)
}
await check('ui-applied.json',model)
await s.getByRole('button',{name:'↶',exact:true}).click(); await check('ui-undo.json',stock)
await s.getByRole('button',{name:'↷',exact:true}).click(); await check('ui-redo.json',model)
await page.reload();await check('ui-reloaded.json',model)
await s.getByRole('tab',{name:'Сцена',exact:true}).click()
await s.getByRole('button',{name:'Six arm stock',exact:true}).click()
await download('STEP выбранного тела · текущая геометрия','ui.step')
console.log('apply undo redo reload and step passed')
}finally{await browser.close()}
