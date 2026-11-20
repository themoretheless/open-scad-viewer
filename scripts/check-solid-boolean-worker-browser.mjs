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
  const url=new URL(req.url,'http://localhost')
  if(url.pathname==='/favicon.ico'||url.pathname==='/__openscada/mcp-editor'){res.writeHead(204).end();return}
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
 page=await browser.newPage({acceptDownloads:true,viewport:{width:1440,height:1100}})
 page.on('pageerror',e=>renderErrors.push(String(e)));page.on('console',m=>{if(m.type()==='error')renderErrors.push(m.text())})
 await page.addInitScript(theme=>{
  localStorage.setItem('scad-theme-selection',theme)
  window.__failBoolean=false;window.__booleanRequests=0;window.__holdBoolean=false;window.__lateBoolean=null;window.__booleanTerminated=false;const NativeWorker=window.Worker
  window.Worker=class extends NativeWorker {
   postMessage(message,...args){
    if(message?.job?.kind==='boolean'){
     window.__booleanRequests++
     if(window.__failBoolean){window.__failBoolean=false;const callback=this.onmessage;this.onmessage=()=>callback?.call(this,{data:{version:1,id:message.id,kind:'boolean',ok:false,error:{name:'Error',code:'CAD_CRASH',message:'Injected internal failure'}}})}
     if(window.__holdBoolean){this.held=true;const callback=this.onmessage;this.onmessage=event=>{if(event.data?.ok===true)window.__lateBoolean=fail=>callback?.call(this,fail?{data:{...event.data,ok:false,error:{name:'Error',code:'CAD_CRASH',message:'Late cancelled Boolean'}}}:event)}}
    }
    return super.postMessage(message,...args)
   }
   terminate(){if(this.held)window.__booleanTerminated=true;return super.terminate()}
  }
  if(!navigator.gpu)return
  const request=navigator.gpu.requestAdapter.bind(navigator.gpu)
  navigator.gpu.requestAdapter=async(...args)=>{const adapter=await request(...args);if(adapter){const make=adapter.requestDevice.bind(adapter);adapter.requestDevice=async(...args)=>{const device=await make(...args);window.__qualificationGpuDevice=device;return device}}return adapter}
 },theme)
 const origin=process.env.SOLID_BROWSER_ORIGIN??`http://127.0.0.1:${server.address().port}`
 await page.goto(origin)
 let tabPresses=0
 async function tabTo(locator){
  for(let i=0;i<250;i++){
   if(await locator.evaluate(el=>el===document.activeElement))return
   await page.keyboard.press('Tab');tabPresses++
  }
  throw Error('Target is unreachable through sequential Tab navigation: '+await locator.getAttribute('aria-label'))
 }
 async function activate(locator){
  if(keyboard){await tabTo(locator);await page.keyboard.press('Enter')}
  else await locator.click()
 }
 const solid=page.getByRole('region',{name:'Solid — CAD-лепка',exact:true})
 let downloads=0
 const menu=solid.locator('summary[title="Файл"]')
 async function openMenu(){if(await menu.evaluate(e=>!e.parentElement.open))await activate(menu)}
 async function download(label,file,json=true){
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
 const stepParts=[]
 async function measureExport(name,file,volumeMm3,boundsMm){
  const step=await download('STEP выбранного тела · текущая геометрия',file,false)
  stepParts.push({name,file,sha256:createHash('sha256').update(step).digest('hex'),expected:{volumeMm3,boundsMm}})
 }
 const fixture=JSON.parse(await readFile('docs/qualification/cad-roadmap-2026-09-28/async-scene-edit/mouse/before.json','utf8'))
 const source=fixture.bodies.find(b=>!b.instance)
 const original={version:1,sketches:[],bodies:[{...structuredClone(source),id:'stock',name:'Stock'},{...structuredClone(source),id:'cutter',name:'Cutter'}]}
 await openMenu();await solid.locator('input[accept=".json,application/json"]').setInputFiles({name:'empty.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(original))})
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 async function command(name){await activate(page.getByRole('button',{name:'Команды',exact:true}));const search=page.getByRole('combobox',{name:'Search commands / Поиск команд'});if(keyboard){await tabTo(search);await page.keyboard.insertText(name);await page.keyboard.press('Enter')}else{await search.fill(name);await page.locator('[data-command-id][aria-selected="true"]').click()}}
 async function input(locator,value){if(keyboard){await tabTo(locator);await page.keyboard.press('ControlOrMeta+A');await page.keyboard.insertText(value)}else await locator.fill(value)}
 const apply=solid.getByRole('button',{name:'Готово · Enter',exact:true})
 await activate(solid.getByRole('tab',{name:'Сцена',exact:true}))
 await activate(solid.getByRole('button',{name:'Cutter',exact:true}))
 await command('Transform selection');await input(solid.getByLabel('X',{exact:true}),'5');await activate(apply)
 await apply.waitFor({state:'hidden'})
 await solid.getByRole('status',{name:'Сохранено в браузере',exact:true}).waitFor()
 const before=await download('Скачать проект JSON','before.json');assert.equal(before.bodies.length,2)
 assert.equal(Math.min(...before.bodies[1].brep.vertices.map(vertex=>vertex.point[0])),-5)
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 async function selectPair(){
  await activate(solid.getByRole('button',{name:'Stock',exact:true}))
  const cutter=solid.getByRole('button',{name:'Cutter',exact:true})
  if(keyboard){await tabTo(cutter);await page.keyboard.down('Shift');await page.keyboard.press('Enter');await page.keyboard.up('Shift')}
  else await cutter.click({modifiers:['Shift']})
 }
 const cancelledOperations=[]
 async function checkCancellation(name,file,switchWorkspace=false){
  await page.evaluate(()=>{window.__holdBoolean=true;window.__lateBoolean=null;window.__booleanTerminated=false})
  await runBoolean(name)
  await page.waitForFunction(()=>typeof window.__lateBoolean==='function')
  if(!cancelledOperations.length)await writeFile(path.join(directory,'pending-focus.json'),JSON.stringify(await page.evaluate(()=>({tag:document.activeElement?.tagName,html:document.activeElement?.outerHTML,pending:document.body.innerText.includes('Boolean')})),null,2))
  if(switchWorkspace)await page.getByRole('button',{name:'Mesh',exact:true}).click()
  else if(keyboard)await page.keyboard.press('Escape')
  else await solid.locator('.command-guidance').getByRole('button',{name:/Esc.*отмена/i}).click()
  await page.waitForFunction(()=>window.__booleanTerminated)
  await page.evaluate(()=>{window.__holdBoolean=false;window.__lateBoolean();window.__lateBoolean(true)})
  if(switchWorkspace)await page.getByRole('button',{name:'Solid',exact:true}).click()
  assert.equal(await solid.locator('[data-preview-body]').count(),0)
  assert.equal(await solid.locator('.error-bar[role="alert"]').count(),0)
  assert.deepEqual(await download('Скачать проект JSON',file),before)
  if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
  cancelledOperations.push(name)
 }
 await checkCancellation('Union bodies','cancelled.json',process.argv.includes('--context-switch'))
 const failedOperations=[]
 async function runBoolean(name){
  await selectPair()
  await command(name)
  if(name==='B-rep A − B')await activate(solid.getByRole('dialog',{name:'Вычесть: A − B',exact:true}).getByRole('button',{name:'Готово · Enter',exact:true}))
 }
 async function checkFailure(name,file){
  if(!process.argv.includes('--fail-operation'))return
  await page.evaluate(()=>window.__failBoolean=true)
  await runBoolean(name)
  await page.getByRole('alert').filter({hasText:'Вычисление прервано из-за сбоя. Модель не изменена. Повторите операцию с выбранными телами.'}).waitFor()
  assert.deepEqual(await download('Скачать проект JSON',file),before)
  if(!failedOperations.length)await page.screenshot({path:path.join(directory,'boolean-error.png')})
  if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
  failedOperations.push(name)
 }
 await checkFailure('Union bodies','failed.json')
 await selectPair();await command('Union bodies')
 await solid.getByRole('button',{name:'Cutter',exact:true}).waitFor({state:'detached'})
 const united=await download('Скачать проект JSON','union.json');assert.equal(united.bodies.length,1);assert.equal(united.bodies[0].id,'stock')
 await measureExport('Worker union','union.step',10000,[[-10,-10,0],[15,10,20]])
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 await activate(solid.getByRole('button',{name:'↶',exact:true}))
 await checkCancellation('Intersect bodies','cancelled-intersection.json')
 await checkFailure('Intersect bodies','failed-intersection.json')
 await runBoolean('Intersect bodies')
 await solid.getByRole('button',{name:'Cutter',exact:true}).waitFor({state:'detached'})
 const overlap=await download('Скачать проект JSON','intersection.json')
 assert.equal(overlap.bodies.length,1)
 assert.equal(overlap.bodies[0].id,'stock')
 const points=overlap.bodies[0].brep.vertices.map(v=>v.point)
 await measureExport('Worker intersection','intersection.step',6000,[[-5,-10,0],[10,10,20]])
 assert.deepEqual([0,1,2].map(k=>[Math.min(...points.map(p=>p[k])),Math.max(...points.map(p=>p[k]))]),[[-5,10],[-10,10],[0,20]])
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 await activate(solid.getByRole('button',{name:'↶',exact:true}))
 await checkCancellation('B-rep A − B','cancelled-subtraction.json')
 await checkFailure('B-rep A − B','failed-subtraction.json')
 await runBoolean('B-rep A − B')
 await solid.getByRole('dialog',{name:'Вычесть: A − B',exact:true}).waitFor({state:'detached'})
 const requests=await page.evaluate(()=>window.__booleanRequests);assert.equal(requests,process.argv.includes('--fail-operation')?9:6)
 await page.screenshot({path:path.join(directory,'boolean-result.png')})
 const changed=await download('Скачать проект JSON','subtracted.json');assert.equal(changed.bodies.length,1);assert.equal(changed.bodies[0].id,'stock')
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 await measureExport('Worker subtraction','browser-boolean.step',2000,[[-10,-10,0],[-5,10,20]])
 await writeFile(path.join(directory,'manifest.json'),JSON.stringify({schema:'cad-roadmap-step/1',units:'mm',toleranceMm:1e-6,relativeVolumeTolerance:1e-8,parts:stepParts}))
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 await activate(solid.getByRole('button',{name:'↶',exact:true}))
 const undone=await download('Скачать проект JSON','undone.json');assert.deepEqual(undone.bodies,before.bodies)
 if(await menu.evaluate(e=>e.parentElement.open))await activate(menu)
 await activate(solid.getByRole('button',{name:'↷',exact:true}))
 const redone=await download('Скачать проект JSON','redone.json');assert.deepEqual(redone.bodies,changed.bodies)
 assert.deepEqual(renderErrors,[])
 const report={browser:browser.version(),workerRequests:requests,booleanOperations:3,cancelledOperations,failedOperations,cancelledLateSuccess:true,cancelledLateFailure:true,contextSwitch:process.argv.includes('--context-switch'),retryFailure:process.argv.includes('--fail-operation'),undoRedo:true,keyboard,tabPresses,downloads}
 await writeFile(path.join(directory,'boolean-browser.json'),JSON.stringify(report,null,2)+'\n');console.log(report)
}catch(error){if(page){await page.screenshot({path:path.join(directory,'failure.png')}).catch(()=>{});await writeFile(path.join(directory,'failure.txt'),await page.locator('body').innerText().catch(()=>''))}throw error}finally{await browser?.close();await new Promise(resolve=>server.close(resolve))}
