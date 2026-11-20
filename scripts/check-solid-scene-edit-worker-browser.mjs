import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {createServer} from 'node:http'
import {readFile,mkdir,writeFile} from 'node:fs/promises'
import path from 'node:path'
import {loadQualificationPlaywrightPackage} from './qualificationPlaywrightPackage.mjs'
const root=path.resolve(process.env.SOLID_QUALIFICATION_DIST??'dist'),directory=path.resolve(process.argv[2]??'/tmp/solid-profile-offset')
const keyboard=process.argv.includes('--keyboard'),theme=process.argv.find(a=>a.startsWith('--theme='))?.slice(8)??'system'
assert.ok(['system','dark','light','nord','solarized'].includes(theme))
await mkdir(directory,{recursive:true})
const server=createServer(async(req,res)=>{
 try {
  const url=new URL(req.url,'http://localhost');if(url.pathname==='/favicon.ico'||url.pathname==='/__openscada/mcp-editor'){res.writeHead(204).end();return}
  const file=path.resolve(root,'.'+(url.pathname==='/'?'/index.html':decodeURIComponent(url.pathname)))
  if(!file.startsWith(root+path.sep)){res.writeHead(403).end();return}
  res.setHeader('Content-Type',file.endsWith('.html')?'text/html':file.endsWith('.js')?'text/javascript':file.endsWith('.css')?'text/css':file.endsWith('.wasm')?'application/wasm':'application/octet-stream')
  res.end(await readFile(file))
 }catch{res.writeHead(404).end()}
})
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve))
let browser,page
const renderErrors=[]
try {
 const {playwright}=await loadQualificationPlaywrightPackage()
 browser=await playwright.chromium.launch({headless:process.env.SOLID_GPU_HEADED!=='1',args:['--enable-unsafe-webgpu'],...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})})
 page=await browser.newPage({acceptDownloads:true,viewport:{width:1440,height:1000}})
 page.on('pageerror',e=>renderErrors.push(String(e)));page.on('console',m=>{if(m.type()==='error')renderErrors.push(m.text())})
 await page.addInitScript(()=>{
  window.__sceneEditRequests=0;window.__holdTransform=false;window.__lateTransform=null;window.__transformTerminated=false;const NativeWorker=window.Worker
  window.Worker=class extends NativeWorker {
   postMessage(message,...args){if(message?.job?.kind==='sceneEdit'){
    window.__sceneEditRequests++
    if(window.__failArray===message.job.options.operation){
     window.__failArray=null
     const handler=this.onmessage
     this.onmessage=event=>{
      if(event.data?.id!==message.id||event.data.ok===undefined)return handler.call(this,event)
      this.onmessage=handler
      handler.call(this,{data:{...event.data,ok:false,error:{name:'Error',code:'CAD_CRASH',message:'Injected array worker failure'}}})
     }
    }
    if(window.__holdTransform&&message.job.options?.operation===(window.__heldOperation??'transform')){
     this.held=true;const callback=this.onmessage
     this.onmessage=event=>{if(event.data?.ok===true&&(window.__heldOperation||message.job.options.x===5))window.__lateTransform=failed=>callback?.call(this,failed?{data:{...event.data,ok:false,error:{name:'Error',code:'CAD_CRASH',message:'Late array failure'}}}:event)}
    }
   }return super.postMessage(message,...args)}
   terminate(){if(this.held)window.__transformTerminated=true;return super.terminate()}
  }
  if(!navigator.gpu)return
  const request=navigator.gpu.requestAdapter.bind(navigator.gpu)
  navigator.gpu.requestAdapter=async(...args)=>{const adapter=await request(...args);if(adapter){const make=adapter.requestDevice.bind(adapter);adapter.requestDevice=async(...args)=>{const device=await make(...args);window.__qualificationGpuDevice=device;return device}}return adapter}
 })
 const origin=process.env.SOLID_BROWSER_ORIGIN??`http://127.0.0.1:${server.address().port}`
 await page.goto(origin)
 if(theme!=='system')await page.getByRole('combobox',{name:'Тема',exact:true}).selectOption(theme)
 let tabPresses=0
 async function tabTo(locator){
  for(let i=0;i<250;i++){
   if(await locator.evaluate(el=>el===document.activeElement))return
   await page.keyboard.press('Tab');tabPresses++
  }
  throw Error('Target is unreachable through sequential Tab navigation: '+await locator.getAttribute('aria-label'))
 }
 async function activate(locator){
  await locator.waitFor({state:'visible'});await page.waitForFunction(e=>!e.disabled,await locator.elementHandle())
  if(keyboard){await tabTo(locator);await page.keyboard.press('Enter')}
  else await locator.click()
 }
 const solid=page.getByRole('region',{name:'Solid — CAD-лепка',exact:true})
 let downloads=0
 const menu=solid.locator('summary[title="Файл"]')
 async function openMenu(){if(await menu.evaluate(e=>!e.parentElement.open))await activate(menu)}
 async function download(label,file,json=true){
  await solid.getByRole('status',{name:'history-restore',exact:true}).waitFor({state:'hidden'})
  await openMenu()
  const pending=page.waitForEvent('download',{timeout:20000})
  await activate(solid.getByRole('button',{name:label,exact:true}))
  const item=await pending
  assert.equal(await item.failure(),null)
  await item.saveAs(path.join(directory,file));downloads++
  if(keyboard){
   await page.keyboard.press('Escape')
   assert.equal(await menu.evaluate(e=>e.parentElement.open),false)
   assert.equal(await menu.evaluate(e=>e===document.activeElement),true)
  }
  const text=await readFile(path.join(directory,file),'utf8')
  return json?JSON.parse(text):text
 }
 const original={version:1,sketches:[],bodies:[]}
 await openMenu();await solid.locator('input[accept=".json,application/json"]').setInputFiles({name:'empty.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(original))})
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 await activate(solid.getByRole('tab',{name:'Сцена',exact:true}))
 async function command(name){await activate(page.getByRole('button',{name:'Команды',exact:true}));const search=page.getByRole('combobox',{name:'Search commands / Поиск команд'});if(keyboard){await tabTo(search);await page.keyboard.insertText(name);await page.keyboard.press('Enter')}else{await search.fill(name);await search.press('Enter')}}
 async function input(locator,value){if(keyboard){await tabTo(locator);await page.keyboard.press('ControlOrMeta+A');await page.keyboard.insertText(value)}else await locator.fill(value)}
 const apply=solid.getByRole('button',{name:'Готово · Enter',exact:true})
 await command('Box')
 await solid.getByRole('button',{name:'Куб · 3D',exact:true}).waitFor({state:'visible'})
 await solid.getByRole('status',{name:'primitive-build',exact:true}).waitFor({state:'hidden'})
 if(process.argv.includes('--arrays')){
  async function snapshot(file){
   const value=await download('Скачать проект JSON',file+'.json')
   if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
   return value
  }
  const original=await snapshot('original')
  const source=original.bodies[0]
  for(const [operation,title,count] of [['instance-array','Linked instance array',4],['live-pattern','Live array',6]]){
   await activate(solid.getByRole('button',{name:source.name,exact:true}))
   await page.evaluate(op=>{window.__heldOperation=op;window.__holdTransform=true;window.__lateTransform=null;window.__transformTerminated=false},operation)
   await command(title)
   await page.waitForFunction(()=>typeof window.__lateTransform==='function')
   await page.keyboard.press('Escape')
   await page.waitForFunction(()=>window.__transformTerminated)
   await page.evaluate(()=>{window.__holdTransform=false;window.__lateTransform()})
   assert.deepEqual(await snapshot(operation+'-cancelled'),original)
   await page.evaluate(op=>{window.__failArray=op},operation)
   await command(title)
   const retry=solid.getByRole('button',{name:'Повторить вычисление',exact:true})
   await retry.waitFor()
   assert.equal(await apply.isDisabled(),true)
   assert.deepEqual(await snapshot(operation+'-failed'),original)
   const requestsBeforeRetry=await page.evaluate(()=>window.__sceneEditRequests)
   await activate(retry)
   await apply.click({trial:true})
   assert.ok(await page.evaluate(()=>window.__sceneEditRequests)>requestsBeforeRetry)
   await activate(apply)
   await apply.waitFor({state:'hidden'})
   const applied=await snapshot(operation+'-applied')
   assert.equal(applied.bodies.length,count)
   const copies=applied.bodies.filter(body=>body.id!==source.id)
   assert.equal(new Set(copies.map(copy=>copy.id)).size,count-1)
   const appliedSource=applied.bodies.find(body=>body.id===source.id)
   assert.deepEqual(appliedSource.brep,source.brep)
   const expected=operation==='instance-array'?[[10,0],[20,0],[30,0]]:[[15,0],[30,0],[0,25],[15,25],[30,25]]
   assert.deepEqual(copies.map(copy=>copy.instance.matrix.slice(0,2).map(row=>row[3])),expected)
   if(operation==='live-pattern')assert.deepEqual(appliedSource.livePattern,{kind:'grid',rows:2,columns:3,spacing:[15,25]})
   for(const copy of copies){
    assert.equal(copy.instance.sourceId,source.id)
    assert.equal(copy.mesh,undefined)
   }
   await activate(solid.getByRole('button',{name:'↶',exact:true}))
   assert.deepEqual(await snapshot(operation+'-undo'),original)
   await activate(solid.getByRole('button',{name:'↷',exact:true}))
   assert.deepEqual(await snapshot(operation+'-redo'),applied)
   await solid.getByRole('status',{name:'Сохранено в браузере',exact:true}).waitFor()
   await page.reload()
   await solid.getByRole('button',{name:source.name,exact:true}).waitFor()
   assert.deepEqual(await snapshot(operation+'-reload'),applied)
   await activate(solid.getByRole('button',{name:source.name,exact:true}))
   await page.evaluate(op=>{window.__heldOperation=op;window.__holdTransform=true;window.__lateTransform=null;window.__transformTerminated=false},operation)
   await command(title)
   await page.waitForFunction(()=>typeof window.__lateTransform==='function')
   await openMenu()
   await solid.locator('input[accept=".json,application/json"]').setInputFiles(path.join(directory,'original.json'))
   await page.waitForFunction(()=>window.__transformTerminated)
   await solid.getByRole('button',{name:copies[0].name,exact:true}).waitFor({state:'detached'})
   if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
   assert.deepEqual(await snapshot(operation+'-replacement'),original)
   await page.evaluate(()=>{window.__holdTransform=false;window.__lateTransform(false);window.__lateTransform(true)})
   assert.deepEqual(await snapshot(operation+'-late-replacement'),original)
   assert.equal(await solid.locator('[data-preview-body]').count(),0)
  }
  assert.deepEqual(renderErrors,[])
  await writeFile(path.join(directory,'arrays.json'),JSON.stringify({keyboard,tabPresses,linkedCopies:3,gridCopies:5,retry:true,replacementIgnoredLateSuccessAndFailure:true,cancelledLateSuccess:true,undoRedoReload:true}))
 }else{
 await command('Create linked instance');await activate(apply)
 if(process.argv.includes('--instance-placement')||process.argv.includes('--absolute-placement')){
  const created=await download('Скачать проект JSON','instance-created.json')
  if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
  const linked=created.bodies.find(body=>body.instance);assert.ok(linked)
  const absolute=process.argv.includes('--absolute-placement')
  await command(absolute?'Place instance':'Transform instance')
  await input(solid.getByLabel(/^X/),'7')
  await activate(apply)
  const placed=await download('Скачать проект JSON','instance-placed.json')
  assert.deepEqual(placed.bodies.find(body=>!body.instance),created.bodies.find(body=>!body.instance))
  const actual=placed.bodies.find(body=>body.id===linked.id)
  assert.equal(actual.instance.sourceId,linked.instance.sourceId)
  const expectedMatrix=structuredClone(linked.instance.matrix);if(absolute)expectedMatrix[0][3]=7;else expectedMatrix[0][3]+=7
  assert.deepEqual(actual.instance.matrix,expectedMatrix)
  assert.equal(actual.mesh,undefined,'Compact export stores linked placement rather than duplicate geometry')
  if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
  await activate(solid.getByRole('button',{name:'↶',exact:true}))
  await solid.getByRole('status',{name:'history-restore',exact:true}).waitFor({state:'hidden'})
  await solid.getByRole('status',{name:'Сохранено в браузере',exact:true}).waitFor()
  assert.deepEqual(await download('Скачать проект JSON','instance-placement-undone.json'),created)
  if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 }
 await activate(solid.getByRole('tab',{name:'Свойства',exact:true}))
 await activate(solid.getByRole('button',{name:'Выбрать источник экземпляра',exact:true}))
 const before=await download('Скачать проект JSON','before.json');assert.equal(before.bodies.length,2)
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 await page.evaluate(()=>window.__holdTransform=true)
 await command('Transform selection')
 await input(solid.getByLabel(/^X/),'5')
 await page.waitForFunction(()=>typeof window.__lateTransform==='function')
 if(process.argv.includes('--invalid-input')){
  await page.evaluate(()=>window.__transformTerminated=false)
  await input(solid.getByLabel(/^X/),'-')
  assert.equal(await solid.getByLabel(/^X/).getAttribute('aria-invalid'),'true')
  if(process.argv.includes('--field-errors')){
   const field=solid.getByLabel('X',{exact:true})
   const errorId=await field.getAttribute('aria-errormessage')
   assert.ok(errorId)
   assert.ok((await field.getAttribute('aria-describedby')).split(' ').includes(errorId))
   assert.equal(await page.locator('[id="'+errorId+'"]').innerText(),'Введите конечное число')
  }
  await page.waitForFunction(()=>window.__transformTerminated)
  await page.evaluate(()=>window.__lateTransform())
  assert.equal(await solid.locator('[data-preview-body]').count(),0)
  assert.equal(await apply.isDisabled(),true)
  if(process.argv.includes('--field-errors')){
   const field=solid.getByLabel('X',{exact:true}),errorId=await field.getAttribute('aria-errormessage')
   await input(field,'5')
   assert.equal(await field.getAttribute('aria-invalid'),'false')
   assert.equal(await field.getAttribute('aria-errormessage'),null)
   assert.equal(await field.getAttribute('aria-describedby'),null)
   assert.equal(await page.locator('[id="'+errorId+'"]').count(),0)
  }
 }
 await page.keyboard.press('Escape');await page.waitForFunction(()=>window.__transformTerminated)
 await page.evaluate(()=>{window.__holdTransform=false;window.__lateTransform()})
 assert.deepEqual(await download('Скачать проект JSON','cancelled.json'),before)
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 await command('Transform selection')
 await input(solid.getByLabel(/^X/),'5')
 await apply.click({trial:true})
 assert.deepEqual(new Set(await solid.locator('[data-preview-body]').evaluateAll(nodes=>nodes.map(n=>n.getAttribute('data-preview-body')))),new Set(before.bodies.map(b=>b.id)))
 const requests=await page.evaluate(()=>window.__sceneEditRequests);assert.ok(requests>0)
 await page.screenshot({path:path.join(directory,'scene-edit-preview.png')})
 await activate(apply);assert.equal(await page.evaluate(()=>window.__sceneEditRequests),requests)
 const changed=await download('Скачать проект JSON','transformed.json');assert.equal(changed.bodies.length,2)
 assert.equal(changed.bodies[0].id,before.bodies[0].id);assert.equal(changed.bodies[1].id,before.bodies[1].id);assert.equal(changed.bodies[1].instance.sourceId,changed.bodies[0].id)
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 const step=await download('STEP выбранного тела · текущая геометрия','browser-transform.step',false)
 await writeFile(path.join(directory,'manifest.json'),JSON.stringify({schema:'cad-roadmap-step/1',units:'mm',toleranceMm:1e-6,relativeVolumeTolerance:1e-8,parts:[{name:'Worker source transform',file:'browser-transform.step',sha256:createHash('sha256').update(step).digest('hex'),expected:{volumeMm3:8000,boundsMm:[[-5,-10,0],[15,10,20]]}}]}))
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 await activate(solid.getByRole('button',{name:'↶',exact:true}))
 const undone=await download('Скачать проект JSON','undone.json');assert.deepEqual(undone.bodies,before.bodies)
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 await activate(solid.getByRole('button',{name:'↷',exact:true}))
 const redone=await download('Скачать проект JSON','redone.json');assert.deepEqual(redone.bodies,changed.bodies)
 if(process.argv.includes('--object-history')){
  async function snapshot(file){const value=await download('Скачать проект JSON',file);if(await menu.evaluate(e=>e.parentElement.open))await activate(menu);return value}
  async function historyRoundtrip(before,after,key){
   await activate(solid.getByRole('button',{name:'↶',exact:true}));assert.deepEqual(await snapshot(key+'-undo.json'),before)
   await activate(solid.getByRole('button',{name:'↷',exact:true}));assert.deepEqual(await snapshot(key+'-redo.json'),after)
  }
  if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
  await activate(solid.getByRole('tab',{name:'Сцена',exact:true}))
  await activate(solid.getByRole('button',{name:redone.bodies[0].name,exact:true}))
  await command('Duplicate')
  await page.waitForFunction(count=>document.querySelectorAll('.scene-list .object-row').length===count,redone.bodies.length+1)
  const duplicated=await snapshot('duplicated.json')
  assert.equal(duplicated.bodies.length,3);assert.deepEqual(duplicated.bodies.slice(0,2),redone.bodies)
  const copy=duplicated.bodies[2];assert.ok(!redone.bodies.some(b=>b.id===copy.id))
  await historyRoundtrip(redone,duplicated,'duplicate')
  await activate(solid.getByRole('button',{name:copy.name,exact:true}));await command('Delete')
  await solid.getByRole('button',{name:copy.name,exact:true}).waitFor({state:'detached'})
  const deleted=await snapshot('deleted-copy.json');assert.deepEqual(deleted,redone)
  await historyRoundtrip(duplicated,deleted,'delete')
  const linked=deleted.bodies.find(b=>b.instance),source=deleted.bodies.find(b=>b.id===linked.instance.sourceId)
  await activate(solid.getByRole('button',{name:linked.name,exact:true}));await command('Make independent')
  await solid.getByText('Создаётся независимое тело. Esc — отменить.',{exact:true}).waitFor({state:'hidden'})
  const detached=await snapshot('detached.json'),body=detached.bodies.find(b=>b.id===linked.id)
  assert.equal(body.instance,undefined);assert.ok(body.brep);assert.deepEqual(detached.bodies.find(b=>b.id===source.id),source)
  const expected=source.brep.vertices.map(v=>linked.instance.matrix.slice(0,3).map(row=>row[0]*v.point[0]+row[1]*v.point[1]+row[2]*v.point[2]+row[3]))
  for(let axis=0;axis<3;axis++)for(const fn of [Math.min,Math.max])assert.ok(Math.abs(fn(...body.brep.vertices.map(v=>v.point[axis]))-fn(...expected.map(p=>p[axis])))<1e-8)
  await historyRoundtrip(deleted,detached,'detach')
  await solid.getByRole('status',{name:'Сохранено в браузере',exact:true}).waitFor();await page.reload()
  await solid.getByRole('status',{name:'history-restore',exact:true}).waitFor({state:'hidden'})
  assert.deepEqual(await snapshot('object-reloaded.json'),detached)
 }
 assert.deepEqual(renderErrors,[])
 const gpuActive=await solid.locator('.gpu-layer').evaluate(c=>c.style.visibility==='visible');if(process.argv.includes('--require-gpu'))assert.equal(gpuActive,true)
 const report={gpuActive,browser:browser.version(),workerRequests:requests,applyWithoutNewWorkerRequest:true,cancelledLateSuccess:true,invalidInput:process.argv.includes('--invalid-input'),fieldErrors:process.argv.includes('--field-errors'),undoRedo:true,objectHistory:process.argv.includes('--object-history'),keyboard,tabPresses,downloads}
 await writeFile(path.join(directory,'scene-edit-browser.json'),JSON.stringify(report,null,2)+'\n');console.log(report)
 }
}catch(error){if(page){await page.screenshot({path:path.join(directory,'failure.png')}).catch(()=>{});await writeFile(path.join(directory,'failure.txt'),await page.locator('body').innerText().catch(()=>''))}throw error}finally{await browser?.close();await new Promise(resolve=>server.close(resolve))}
