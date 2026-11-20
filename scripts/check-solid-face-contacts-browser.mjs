import {createHash} from 'node:crypto'
import assert from 'node:assert/strict'
import {createServer} from 'node:http'
import {readFile,mkdir,writeFile} from 'node:fs/promises'
import path from 'node:path'
import {loadQualificationPlaywrightPackage} from './qualificationPlaywrightPackage.mjs'
const root=path.resolve(process.env.SOLID_QUALIFICATION_DIST??'dist'),directory=path.resolve(process.argv[2]??'/tmp/solid-face-contacts')
const keyboard=process.argv.includes('--keyboard'),theme=process.argv.find(a=>a.startsWith('--theme='))?.slice(8)??'system'
assert.ok(['system','dark','light','nord','solarized'].includes(theme))
await mkdir(directory,{recursive:true})
const server=createServer(async(req,res)=>{
 try {
  const url=new URL(req.url,'http://localhost'),file=path.resolve(root,'.'+(url.pathname==='/'?'/index.html':decodeURIComponent(url.pathname)))
  if(!file.startsWith(root+path.sep)){res.writeHead(403).end();return}
  res.setHeader('Content-Type',file.endsWith('.html')?'text/html':file.endsWith('.js')?'text/javascript':file.endsWith('.css')?'text/css':file.endsWith('.wasm')?'application/wasm':'application/octet-stream')
  res.end(await readFile(file))
 }catch{res.writeHead(404).end()}
})
await new Promise(resolve=>server.listen(0,'127.0.0.1',resolve))
let browser,page
const errors=[]
try {
 const {playwright}=await loadQualificationPlaywrightPackage()
 browser=await playwright.chromium.launch({headless:true,...(process.env.CHROMIUM_EXECUTABLE?{executablePath:process.env.CHROMIUM_EXECUTABLE}:{})})
 page=await browser.newPage({acceptDownloads:true,viewport:{width:1440,height:1100}});page.on('pageerror',e=>errors.push(String(e)))
 await page.addInitScript(()=>{
  const Native=window.Worker;window.__contactsRequests=0;window.__selfResults=[]
  window.Worker=class extends Native {
   constructor(...args){super(...args);this.addEventListener('message',e=>{if(e.data?.kind==='selfIntersection'&&e.data.ok)window.__selfResults.push(e.data.result)})}
   postMessage(message,...args){
    if(message?.job?.kind==='faceContacts'){
     window.__contactsRequests++
     if(window.__contactsFail){window.__contactsFail=false;queueMicrotask(()=>this.onerror?.({message:'Injected contact failure'}));return}
     if(window.__contactsHold){this.held=true;window.__contactsHeld=true;const callback=this.onmessage;window.__contactsLate=result=>callback?.({data:{version:1,id:message.id,kind:'faceContacts',ok:true,result}});return}
    }
    return super.postMessage(message,...args)
   }
   terminate(){if(this.held)window.__contactsTerminated=true;return super.terminate()}
  }
 })
 await page.goto(`http://127.0.0.1:${server.address().port}`)
 const solid=page.getByRole('region',{name:'Solid — CAD-лепка',exact:true}),menu=solid.locator('summary[title="Файл"]')
 await solid.waitFor()
 let tabs=0
 async function focus(locator){
  for(let attempt=0;attempt<500;attempt++){
   if(await locator.evaluate(e=>e===document.activeElement))return
   await page.keyboard.press('Tab');tabs++
  }
  throw Error(`Keyboard target must be reachable: ${locator}`)
 }
 async function act(locator){if(keyboard){await focus(locator);await page.keyboard.press('Enter')}else await locator.click()}
 async function number(locator,value){if(keyboard){await focus(locator);await page.keyboard.press('ControlOrMeta+a');await page.keyboard.insertText(value)}else await locator.fill(value)}
 async function ready(){await solid.getByRole('status',{name:'history-restore',exact:true}).waitFor({state:'hidden'});await solid.getByRole('status',{name:'display-refinement',exact:true}).waitFor({state:'hidden'})}
 async function closeMenu(){if(await menu.evaluate(e=>e.parentElement.open))await act(menu)}
 async function importBody(document,name,bodyName){
  await ready()
  if(!await menu.evaluate(e=>e.parentElement.open))await act(menu)
  await solid.locator('input[accept=".json,application/json"]').setInputFiles({name,mimeType:'application/json',buffer:Buffer.from(JSON.stringify(document))})
  await ready()
  await act(solid.getByRole('tab',{name:'Сцена',exact:true}))
  const body=solid.getByRole('button',{name:bodyName,exact:true})
  await body.waitFor()
  await closeMenu()
  await act(body)
 }
 async function exportDoc(name){await ready();if(await menu.evaluate(e=>!e.parentElement.open))await act(menu);const [download]=await Promise.all([page.waitForEvent('download'),act(solid.getByRole('button',{name:'Скачать проект JSON',exact:true}))]);await download.saveAs(path.join(directory,name));await closeMenu();return JSON.parse(await readFile(path.join(directory,name),'utf8'))}
 async function openDiagnostics(){await act(page.getByRole('button',{name:'Команды',exact:true}));const search=page.getByRole('combobox',{name:'Search commands / Поиск команд'});await search.waitFor();if(keyboard){await focus(search);await page.keyboard.insertText('Диагностика тела')}else await search.fill('Диагностика тела');assert.equal(await search.inputValue(),'Диагностика тела');await search.press('Enter')}
 const fixture=JSON.parse(await readFile('tests/fixtures/face-contact-browser.json','utf8'))
 const cube=JSON.parse(await readFile('tests/fixtures/boundary-agreement.json','utf8')).cases.find(c=>c.name==='normal').document
 fixture.document.bodies.push(structuredClone(cube.bodies[0]))
 assert.equal(new Set(fixture.document.bodies.map(b=>b.id)).size,fixture.document.bodies.length)
 await ready();await act(menu);await solid.locator('input[accept=".json,application/json"]').setInputFiles({name:'contacts.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(fixture.document))});await closeMenu();await ready()
 await act(solid.getByRole('tab',{name:'Сцена',exact:true}))
 await act(solid.getByRole('button',{name:'Contact fixture',exact:true}));const before=await exportDoc('before.json')
 await openDiagnostics();await act(solid.getByRole('button',{name:'Проверить контакты граней',exact:true}))
 const summary=solid.locator('[data-testid="face-contacts-summary"]'),panel=solid.locator('fieldset[aria-label="face-contacts"]')
 const expected=`Контактов: ${fixture.result.contactPairCount} · Общих границ: ${fixture.result.sharedBoundaryPairCount} · Не завершено пар: ${fixture.result.unresolvedPairCount} · Не посещено: ${fixture.result.unvisitedPairs}`
 await summary.filter({hasText:expected}).waitFor({timeout:120000})
 await solid.locator('[data-diagnostic="face-contact"]').waitFor()
 const selector=solid.getByRole('combobox',{name:'Найденный контакт',exact:true})
 if(keyboard){await focus(selector);const label=await selector.locator('option').nth(1).textContent();const cdp=await page.context().newCDPSession(page);for(const letter of label)await cdp.send('Input.dispatchKeyEvent',{type:'char',text:letter,key:letter});await page.keyboard.press('Tab');await cdp.detach()}else await selector.selectOption('1')
 assert.equal(await selector.inputValue(),'1')
 const selected=fixture.result.pairs.filter(p=>p.witness)[1].faces.join(',')
 assert.equal(await solid.locator('[data-diagnostic="face-contact"]').getAttribute('data-faces'),selected)
 const marker=await solid.locator('[data-diagnostic="face-contact"] circle').boundingBox();assert.ok(marker&&marker.width>=4&&marker.width<=20&&marker.height>=4&&marker.height<=20,'Contact marker must stay small on screen')
 await page.screenshot({path:path.join(directory,'contacts.png')})
 const limit=solid.getByRole('spinbutton',{name:'Лимит проверки контактов',exact:true})
 await number(limit,'1');await summary.filter({hasText:'Контактов: 0'}).waitFor();assert.equal(await solid.locator('[data-diagnostic="face-contact"]').count(),0)
 await page.screenshot({path:path.join(directory,'partial.png')})
 await number(limit,'0');await panel.getByRole('alert').filter({hasText:'Введите целый лимит'}).waitFor();assert.equal(await limit.getAttribute('aria-invalid'),'true')
 const requests=await page.evaluate(()=>window.__contactsRequests);await number(limit,'-1');assert.equal(await page.evaluate(()=>window.__contactsRequests),requests)
 await page.evaluate(()=>window.__contactsFail=true);await number(limit,'10000');await panel.getByRole('alert').filter({hasText:'Не удалось проверить контакты'}).waitFor()
 await act(panel.getByRole('button',{name:'Повторить проверку контактов',exact:true}));await summary.filter({hasText:expected}).waitFor({timeout:120000})
 await page.evaluate(()=>window.__contactsHold=true);await act(panel.getByRole('button',{name:'Повторить проверку контактов',exact:true}));await page.waitForFunction(()=>window.__contactsHeld)
 await page.keyboard.press('Escape');await page.waitForFunction(()=>window.__contactsTerminated)
 assert.equal(await solid.locator('[data-diagnostic="face-contact"]').count(),0)
 await page.evaluate(()=>window.__contactsHold=false);await openDiagnostics();await summary.filter({hasText:expected}).waitFor({timeout:120000})
 assert.deepEqual(await exportDoc('after.json'),before)
 // A different selection in the same document must invalidate the held result.
 await page.evaluate(()=>{window.__contactsHold=true;window.__contactsHeld=false;window.__contactsTerminated=false});await act(panel.getByRole('button',{name:'Повторить проверку контактов',exact:true}));await page.waitForFunction(()=>window.__contactsHeld)
 await page.evaluate(()=>window.__contactsHold=false)
 await act(solid.getByRole('tab',{name:'Сцена',exact:true}));await act(solid.getByRole('button',{name:'Boundary fixture',exact:true}))
 await page.waitForFunction(()=>window.__contactsTerminated)
 await page.evaluate(result=>window.__contactsLate(result),fixture.result)
 await openDiagnostics()
 await summary.filter({hasText:'Контактов: 0 · Общих границ: 12 · Не завершено пар: 0 · Не посещено: 0'}).waitFor({timeout:120000})
 assert.equal(await solid.locator('[data-diagnostic="face-contact"]').count(),0)
 await act(solid.getByRole('tab',{name:'Сцена',exact:true}));await act(solid.getByRole('button',{name:'Contact fixture',exact:true}));await openDiagnostics()
 await summary.filter({hasText:expected}).waitFor({timeout:120000})
 assert.deepEqual(await exportDoc('selection-after.json'),before)
 await page.evaluate(()=>{window.__contactsHold=true;window.__contactsHeld=false;window.__contactsTerminated=false});await act(panel.getByRole('button',{name:'Повторить проверку контактов',exact:true}));await page.waitForFunction(()=>window.__contactsHeld)
 await page.evaluate(()=>window.__contactsHold=false)
 await act(menu);await solid.locator('input[accept=".json,application/json"]').setInputFiles({name:'cube.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(cube))});await closeMenu();await ready()
 await page.waitForFunction(()=>window.__contactsTerminated)
 await page.evaluate(result=>window.__contactsLate(result),fixture.result)
 await act(solid.getByRole('tab',{name:'Сцена',exact:true}));await act(solid.getByRole('button',{name:'Boundary fixture',exact:true}))
 const cubeBefore=await exportDoc('cube-before.json')
 if(!await panel.isVisible()){
  await openDiagnostics()
  if(!await panel.isVisible())await act(solid.getByRole('button',{name:'Проверить контакты граней',exact:true}))
 }
 await summary.filter({hasText:'Контактов: 0 · Общих границ: 12 · Не завершено пар: 0 · Не посещено: 0'}).waitFor({timeout:120000})
 await panel.getByText('Пары граней разнесены либо имеют лишь подтверждённые общие границы.',{exact:true}).waitFor()
 assert.equal(await solid.locator('[data-diagnostic="face-contact"]').count(),0)
 await page.screenshot({path:path.join(directory,'cube-classified.png')})
 assert.deepEqual(await exportDoc('cube-after.json'),cubeBefore)
 if(process.argv.includes('--self-intersection')){
  const within=panel.getByRole('checkbox',{name:'Проверять внутри граней',exact:true})
  async function toggle(){if(keyboard){await focus(within);await page.keyboard.press('Space')}else await within.click()}
  await toggle()
  await panel.getByText('Отсутствие самопересечений подтверждено.',{exact:true}).waitFor({timeout:120000})
  await number(limit,'1')
  await panel.getByText('Отсутствие самопересечений не доказано.',{exact:true}).waitFor()
  await panel.getByText('Не проверены или не доказаны грани: 2, 3, 4, 5, 6',{exact:true}).waitFor()
  assert.deepEqual(await exportDoc('self-partial.json'),cubeBefore)
  await number(limit,'10000')
  await panel.getByText('Отсутствие самопересечений подтверждено.',{exact:true}).waitFor({timeout:120000})
  await page.screenshot({path:path.join(directory,'self-proven.png')})
  assert.deepEqual(await exportDoc('self-after.json'),cubeBefore)
  await toggle()
 }

 const curved=JSON.parse(await readFile('tests/fixtures/curved-shared-boundary-browser.json','utf8'))
 await act(menu);await solid.locator('input[accept=".json,application/json"]').setInputFiles({name:'curved.json',mimeType:'application/json',buffer:Buffer.from(JSON.stringify(curved.document))});await closeMenu();await ready()
 await act(solid.getByRole('tab',{name:'Сцена',exact:true}))
 const curvedBody=solid.getByRole('button',{name:'Curved shared boundary',exact:true})
 await curvedBody.waitFor()
 await closeMenu()
 await act(curvedBody)
 const curvedBefore=await exportDoc('curved-before.json')
 await openDiagnostics()
 await summary.filter({hasText:'Контактов: 0 · Общих границ: 12 · Не завершено пар: 0 · Не посещено: 0'}).waitFor({timeout:120000})
 assert.equal(await solid.locator('[data-diagnostic="face-contact"]').count(),0)
 await panel.getByText('Пары граней разнесены либо имеют лишь подтверждённые общие границы.',{exact:true}).waitFor()
 await page.screenshot({path:path.join(directory,'curved-shared.png')})
 assert.deepEqual(await exportDoc('curved-after.json'),curvedBefore)
 let projective=null
 if(process.argv.includes('--projective')){
  const fixture=JSON.parse(await readFile('docs/qualification/cad-roadmap-2026-09-28/curved-volume-2026-10-01/projective-face-native.json','utf8'))
  assert.ok(fixture.displayMesh?.positions.length>100,'Sphere needs its original NURBS display mesh')
  const document={version:1,sketches:[],bodies:[{id:'projective-sphere',name:'Projective sphere',brep:fixture.request.model,mesh:{positions:fixture.displayMesh.positions,indices:fixture.displayMesh.indices}}]}
  await importBody(document,'sphere.json','Projective sphere')
  const before=await exportDoc('sphere-before.json');await openDiagnostics()
  const within=panel.getByRole('checkbox',{name:'Проверять внутри граней',exact:true})
  await number(limit,'1000')
  if(!await within.isChecked()){if(keyboard){await focus(within);await page.keyboard.press('Space')}else await within.click()}
  await page.waitForFunction(()=>window.__selfResults.some(r=>r.faces.length===8&&r.maxSpans===1000&&r.allFacesInjective),null,{timeout:120000})
  projective=await page.evaluate(()=>window.__selfResults.findLast(r=>r.faces.length===8&&r.maxSpans===1000))
  assert.ok(projective.spans>1&&projective.spans<=1000);assert.equal(projective.absenceProven,false)
  assert.ok(projective.faces.every(f=>f.result.reason==='global-projective-projection-contraction'))
  await panel.getByText('Отсутствие самопересечений не доказано.',{exact:true}).waitFor()
  await within.scrollIntoViewIfNeeded()
  await page.screenshot({path:path.join(directory,'sphere-projective.png')})
  assert.deepEqual(await exportDoc('sphere-after.json'),before)
  const partialBudget=projective.spans-1
  await number(limit,String(partialBudget))
  await page.waitForFunction(budget=>window.__selfResults.some(r=>r.faces.length===8&&r.maxSpans===budget),partialBudget,{timeout:120000})
  const partial=await page.evaluate(budget=>window.__selfResults.findLast(r=>r.faces.length===8&&r.maxSpans===budget),partialBudget)
  assert.equal(partial.spans,partialBudget);assert.equal(partial.allFacesInjective,false);assert.equal(partial.absenceProven,false)
  await panel.getByText('Не проверены или не доказаны грани: 8',{exact:true}).waitFor()
  await within.scrollIntoViewIfNeeded()
  await page.screenshot({path:path.join(directory,'sphere-projective-partial.png')})
  assert.deepEqual(await exportDoc('sphere-partial-after.json'),before)
 }
 let polar=null,embedding=null
 if(process.argv.includes('--polar')){
  const document=JSON.parse(await readFile('docs/qualification/cad-roadmap-2026-09-28/p1-development-2026-10-02/polar-injectivity/wasm/browser-document.json','utf8'))
  await importBody(document,'polar.json','Polar annular')
  const before=await exportDoc('polar-before.json');await openDiagnostics()
  if(!await panel.isVisible())await act(solid.getByRole('button',{name:'Проверить контакты граней',exact:true}))
  const within=panel.getByRole('checkbox',{name:'Проверять внутри граней',exact:true})
  await number(limit,'4096')
  if(!await within.isChecked()){if(keyboard){await focus(within);await page.keyboard.press('Space')}else await within.click()}
  await page.waitForFunction(()=>window.__selfResults.some(r=>r.faces.length===27&&r.maxSpans===4096),null,{timeout:120000})
  polar=await page.evaluate(()=>window.__selfResults.findLast(r=>r.faces.length===27&&r.maxSpans===4096))
  await writeFile(path.join(directory,'polar-worker-report.json'),JSON.stringify(polar,null,2)+'\n')
  assert.equal(polar.faces.filter(f=>f.result?.proven).length,25)
  assert.equal(polar.faces[5].result.reason,'global-polar-projection-contraction')
  assert.equal(polar.absenceProven,false)
  const unresolved=panel.getByText('Не проверены или не доказаны грани: 1, 11',{exact:true})
  await unresolved.waitFor();await unresolved.scrollIntoViewIfNeeded();await page.screenshot({path:path.join(directory,'polar.png')})
  assert.deepEqual(await exportDoc('polar-after.json'),before)
  if(process.argv.includes('--embedding')){
   const audit=panel.getByRole('checkbox',{name:'Проверять точное совпадение и замыкание границ',exact:true})
   await number(limit,'20480')
   if(!await audit.isChecked()){if(keyboard){await focus(audit);await page.keyboard.press('Space')}else await audit.click()}
   await page.waitForFunction(()=>window.__selfResults.some(r=>r.faces.length===27&&r.maxSpans===20480&&r.boundaryEmbedding?.proven),null,{timeout:180000})
   embedding=await page.evaluate(()=>window.__selfResults.findLast(r=>r.faces.length===27&&r.maxSpans===20480&&r.boundaryEmbedding))
   assert.equal(embedding.absenceProven,true);assert.equal(embedding.visitedPairs,351);assert.equal(embedding.unresolvedPairCount,0)
   assert.equal(embedding.pairs.filter(p=>p.sharedBoundary?.joinedProof?.proven).length,2)
   await panel.getByTestId('boundary-embedding-summary').waitFor()
   assert.equal(await panel.getByTestId('boundary-embedding-summary').innerText(),'Границы согласованы, замкнуты и не пересекаются.')
   await panel.getByText('Отсутствие самопересечений подтверждено.',{exact:true}).waitFor()
   await page.screenshot({path:path.join(directory,'embedding.png')})
   assert.deepEqual(await exportDoc('embedding-after.json'),before)
  }
  await number(limit,'448')
  await page.waitForFunction(()=>window.__selfResults.some(r=>r.faces.length===27&&r.maxSpans===448),null,{timeout:120000})
  const partial=await page.evaluate(()=>window.__selfResults.findLast(r=>r.faces.length===27&&r.maxSpans===448))
  assert.equal(partial.faces[5].result.proven,false);assert.equal(partial.absenceProven,false)
  await panel.getByText('Не проверены или не доказаны грани: 1, 6, 11',{exact:true}).waitFor()
  assert.deepEqual(await exportDoc('polar-partial-after.json'),before)
 }
 let quotient=null
 if(process.argv.includes('--quotient')){
  const documentPath=process.argv.find(a=>a.startsWith('--quotient-document='))?.slice('--quotient-document='.length)??'docs/qualification/cad-roadmap-2026-09-28/p1-development-2026-10-02/pole-quotient/wasm/browser-document.json'
  const document=JSON.parse(await readFile(documentPath,'utf8'))
  await page.evaluate(()=>{window.__selfResults=[]})
  await importBody(document,'quotient.json','Quotient annular')
  const before=await exportDoc('quotient-before.json');await openDiagnostics()
  if(!await panel.isVisible())await act(solid.getByRole('button',{name:'Проверить контакты граней',exact:true}))
  const within=panel.getByRole('checkbox',{name:'Проверять внутри граней',exact:true})
  await number(limit,'4096')
  if(!await within.isChecked()){if(keyboard){await focus(within);await page.keyboard.press('Space')}else await within.click()}
  await page.waitForFunction(()=>window.__selfResults.some(r=>r.faces.length===27&&r.maxSpans===4096),null,{timeout:120000})
  quotient=await page.evaluate(()=>window.__selfResults.findLast(r=>r.faces.length===27&&r.maxSpans===4096))
  assert.equal(quotient.faces.filter(f=>f.result?.proven).length,25)
  assert.equal(quotient.faces[5].result.reason,'global-polar-projection-contraction')
  assert.equal(quotient.absenceProven,false)
  assert.equal(quotient.allFacesInjective,true)
  assert.equal(quotient.faces.filter(f=>f.quotientProof?.proven).length,2)
  await panel.getByText('Все грани проверены на самоналожение.',{exact:true}).waitFor()
  const unresolved=panel.getByText('Самоналожение исключено на гранях со схлопнутой границей: 1, 11. Гладкость в конечной точке не подтверждена.',{exact:true})
  await unresolved.waitFor();await unresolved.scrollIntoViewIfNeeded();await page.screenshot({path:path.join(directory,'quotient.png')})
  assert.deepEqual(await exportDoc('quotient-after.json'),before)
  if(process.argv.includes('--embedding')){
   const audit=panel.getByRole('checkbox',{name:'Проверять точное совпадение и замыкание границ',exact:true})
   await number(limit,'20480')
   if(!await audit.isChecked()){if(keyboard){await focus(audit);await page.keyboard.press('Space')}else await audit.click()}
   await page.waitForFunction(()=>window.__selfResults.some(r=>r.faces.length===27&&r.maxSpans===20480&&r.boundaryEmbedding?.proven),null,{timeout:180000})
   embedding=await page.evaluate(()=>window.__selfResults.findLast(r=>r.faces.length===27&&r.maxSpans===20480&&r.boundaryEmbedding))
   assert.equal(embedding.absenceProven,true);assert.equal(embedding.visitedPairs,351);assert.equal(embedding.unresolvedPairCount,0)
   assert.equal(embedding.pairs.filter(p=>p.sharedBoundary?.joinedProof?.proven).length,2)
   await panel.getByTestId('boundary-embedding-summary').waitFor()
   assert.equal(await panel.getByTestId('boundary-embedding-summary').innerText(),'Границы согласованы, замкнуты и не пересекаются.')
   await panel.getByText('Отсутствие самопересечений подтверждено.',{exact:true}).waitFor()
   await page.screenshot({path:path.join(directory,'embedding.png')})
   assert.deepEqual(await exportDoc('embedding-after.json'),before)
  }
  await number(limit,'448')
  await page.waitForFunction(()=>window.__selfResults.some(r=>r.faces.length===27&&r.maxSpans===448),null,{timeout:120000})
  const partial=await page.evaluate(()=>window.__selfResults.findLast(r=>r.faces.length===27&&r.maxSpans===448))
  assert.equal(partial.faces[5].result.proven,false);assert.equal(partial.absenceProven,false)
  assert.equal(partial.allFacesInjective,false)
  await panel.getByText(/^Не проверены или не доказаны грани:/).waitFor()
  assert.deepEqual(await exportDoc('quotient-partial-after.json'),before)
 }
 assert.deepEqual(errors,[])
 const artifact={geometryWasmSha256:createHash('sha256').update(await readFile(path.join(root,'wasm/geometry-kernel.wasm'))).digest('hex'),indexSha256:createHash('sha256').update(await readFile(path.join(root,'index.html'))).digest('hex')}
 await writeFile(path.join(directory,'result.json'),JSON.stringify({artifact,ok:true,selfIntersection:process.argv.includes('--self-intersection'),projective,polar,quotient,embedding,keyboard,tabs,contactPairCount:fixture.result.contactPairCount,cubeSharedBoundaries:12,cubeClassified:true,curvedSharedBoundaries:12,curvedUnresolvedPairs:0,partial:true,invalidInput:true,retry:true,cancel:true,restart:true,selectionCancellation:true,modelSwitchCancellation:true,staleReplyAfterImport:true,unchanged:true,errors},null,2))
}catch(error){if(page){await page.screenshot({path:path.join(directory,'failure.png')}).catch(()=>{});await writeFile(path.join(directory,'failure.txt'),await page.locator('body').innerText().catch(()=>''))}throw error}
finally{await browser?.close();await new Promise(resolve=>server.close(resolve))}
