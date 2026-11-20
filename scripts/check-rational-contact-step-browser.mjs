import assert from 'node:assert/strict'
import { readFile, writeFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import path from 'node:path'
import {loadQualificationPlaywrightPackage} from './qualificationPlaywrightPackage.mjs'
const base = path.resolve(process.env.SOLID_QUALIFICATION_DIST ?? 'dist')
const qa = path.resolve('output/qualification/rational-contact-locality')

const server = createServer(async (req,res) => {
  const name = new URL(req.url,'http://localhost').pathname
  const file = path.resolve(base, '.'+(name==='/'?'/index.html':name))
  if (!file.startsWith(base+path.sep)) return res.writeHead(403).end()
  try {
    const mime = {'.html':'text/html','.css':'text/css','.js':'text/javascript','.wasm':'application/wasm'}
    res.setHeader('Content-Type',mime[path.extname(file)]??'application/octet-stream')
    res.end(await readFile(file))
  } catch {res.writeHead(404).end()}
})
await new Promise(r=>server.listen(0,'127.0.0.1',r))
let browser,page
try {
  const {playwright}=await loadQualificationPlaywrightPackage()
  browser=await playwright.chromium.launch()
  page=await browser.newPage({acceptDownloads:true})
  await page.goto('http://127.0.0.1:'+server.address().port)
  const solid=page.getByRole('region',{name:'Solid — CAD-лепка',exact:true})
  const menu=solid.locator('summary[title="Файл"]')
  await menu.click()
  const input=solid.locator('input[accept=".step,.stp"]')
  await input.setInputFiles(path.join(qa,'rational.step'))
  await solid.getByText(/AP242:.*оригинал сохранён/).first().waitFor({timeout:120000})
  if(!await menu.evaluate(e=>e.parentElement.open)) await menu.click()
  const download=page.waitForEvent('download')
  await solid.getByRole('button',{name:'STEP выбранного тела · текущая геометрия',exact:true}).click()
  const target=path.join(qa,'rational-browser-roundtrip.step')
  await (await download).saveAs(target)
  assert.deepEqual(await readFile(target),await readFile(path.join(qa,'rational.step')))
  console.log('Browser retained STEP matches original byte for byte')
} catch(error) {
  if(page) await writeFile(path.join(qa,'browser-step-import-failure.txt'),await page.locator('body').innerText())
  throw error
} finally {await browser?.close();await new Promise(r=>server.close(r))}
