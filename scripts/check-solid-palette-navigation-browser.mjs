import assert from 'node:assert/strict'
import { readFile, mkdir, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'
const directory = path.resolve(process.argv[2] ?? '/tmp/solid-palette-navigation')
const origin = process.env.SOLID_BROWSER_ORIGIN
assert.ok(origin, 'Set SOLID_BROWSER_ORIGIN to the running Solid application')
await mkdir(directory, { recursive: true })
let browser, page
const errors = []
try {
  const { playwright } = await loadQualificationPlaywrightPackage()
  browser = await playwright.chromium.launch({
    headless: true,
    ...(process.env.CHROMIUM_EXECUTABLE ? { executablePath: process.env.CHROMIUM_EXECUTABLE } : {}),
  })
  page = await browser.newPage({ acceptDownloads: true, viewport: { width: 1440, height: 1100 } })
  page.on('pageerror', e => {
    errors.push(e.stack ?? String(e))
    console.error(e.stack ?? String(e))
  })
  await page.goto(origin)
  const solid = page.getByRole('region', { name: 'Solid — CAD-лепка', exact: true }),
    menu = solid.locator('summary[title="Файл"]')
  await solid.waitFor()
  async function ready() {
    await solid.getByRole('status', { name: 'history-restore', exact: true }).waitFor({ state: 'hidden' })
    await solid.getByRole('status', { name: 'display-refinement', exact: true }).waitFor({ state: 'hidden' })
  }
  async function closeMenu() {
    if (await menu.evaluate(e => e.parentElement.open)) await menu.click()
  }
  async function exportDoc(file) {
    await ready()
    if (await menu.evaluate(e => !e.parentElement.open)) await menu.click()
    const download = page.waitForEvent('download')
    await solid.getByRole('button', { name: 'Скачать проект JSON', exact: true }).click()
    await (await download).saveAs(path.join(directory, file))
    await closeMenu()
    return JSON.parse(await readFile(path.join(directory, file), 'utf8'))
  }
  const fixture = {
    version: 1,
    sketches: [],
    bodies: [
      {
        id: 'test-cube',
        name: 'Diagnostic cube',
        mesh: {
          positions: [0, 0, 0, 10, 0, 0, 10, 10, 0, 0, 10, 0, 0, 0, 10, 10, 0, 10, 10, 10, 10, 0, 10, 10],
          indices: [
            0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0, 4, 3, 4, 7,
          ],
        },
      },
    ],
  }
  await ready()
  await menu.click()
  await solid
    .locator('input[accept=".json,application/json"]')
    .setInputFiles({
      name: 'diagnostics.json',
      mimeType: 'application/json',
      buffer: Buffer.from(JSON.stringify(fixture)),
    })
  await closeMenu()
  await ready()
  await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
  await solid.getByRole('button', { name: 'Diagnostic cube', exact: true }).click()
  const before = await exportDoc('before.json')
  await page.getByRole('button', { name: 'Команды', exact: true }).click()
  const search = page.getByRole('combobox', { name: 'Search commands / Поиск команд' }),
    options = page.getByRole('dialog').getByRole('option')
  await search.waitFor()
  const rows = await options.evaluateAll(nodes =>
    nodes.map(n => ({
      id: n.id,
      commandId: n.dataset.commandId,
      label: n.querySelector('.command-label')?.textContent,
      disabled: n.getAttribute('aria-disabled') === 'true',
      reason: n.querySelector('.command-disabled-reason')?.textContent,
      describedBy: n.getAttribute('aria-describedby'),
      setSize: Number(n.getAttribute('aria-setsize')),
    })),
  )
  const count = rows.length
  const inventory = JSON.parse(await readFile(path.join(directory, 'inventory.json'), 'utf8'))
  assert.deepEqual(rows.map(r => r.commandId).sort(), inventory.commands.map(c => c.id).sort())
  assert.ok(count > 0)
  assert.equal(new Set(rows.map(r => r.id)).size, count)
  assert.ok(rows.every(row => row.setSize === count))
  for (const row of rows) {
    assert.ok(row.label?.trim())
    if (row.disabled) {
      assert.ok(row.reason?.trim())
      assert.ok(row.describedBy)
    }
  }
  for (let i = 0; i < count; i++) {
    const option = options.nth(i)
    await option.hover()
    if (rows[i].disabled) {
      assert.equal(await option.evaluate(el => document.getElementById(el.getAttribute('aria-describedby'))?.textContent.trim()), rows[i].reason.trim())
      // A physical pointer can click an aria-disabled button; verify the handler refuses it.
      const hit = await option.boundingBox()
      await page.mouse.click(hit.x + hit.width/2, hit.y + hit.height/2)
      assert.equal(await search.isVisible(), true)
    }
    assert.equal(await options.nth(i).getAttribute('aria-selected'), 'true')
  }
  await search.press('Escape')
  await search.waitFor({ state: 'hidden' })
  // The application shortcut opens the application palette. Reopen the same
  // Solid palette before qualifying its keyboard navigation.
  await page.getByRole('button', { name: 'Команды', exact: true }).click()
  await search.waitFor()
  assert.equal(await options.count(), count)
  await search.press('ArrowDown')
  const enabled = new Set(await options.evaluateAll(nodes => nodes.map(n => n.id))),
    visited = new Set()
  for (let i = 0; i < enabled.size; i++) {
    const id = await search.getAttribute('aria-activedescendant')
    assert.ok(enabled.has(id), 'Active ' + id + ' must be one of ' + [...enabled].join(','))
    assert.ok(!visited.has(id))
    visited.add(id)
    assert.equal(await search.evaluate(e => e === document.activeElement), true)
    if ((await page.locator('[id=' + JSON.stringify(id) + ']').getAttribute('aria-disabled')) === 'true') {
      await search.press('Enter')
      assert.equal(await search.isVisible(), true)
    }
    await search.press('ArrowDown')
  }
  assert.deepEqual(visited, enabled)
  assert.equal(visited.size, count)
  await page.screenshot({ path: path.join(directory, 'palette.png') })
  await search.press('Escape')
  const canvas = solid.getByLabel('Холст тел 3D', { exact: true })
  const zoom = solid.getByRole('button', {name:'Приблизить 3d',exact:true})
  const view = () => canvas.getAttribute('viewBox')
  let focused
  for (const method of ['pointer','keyboard','shortcut']) {
    await zoom.click()
    const changed = await view()
    if (method === 'shortcut') {
      await canvas.focus()
      await page.keyboard.press('f')
    } else {
      await page.getByRole('button', {name:'Команды',exact:true}).click()
      const option = page.locator('[data-command-id="focus-selection"]')
      if (method === 'pointer') await option.click()
      else {
        await search.fill('Фокус на выбранном')
        assert.equal(await options.count(),1)
        await search.press('Enter')
      }
      await search.waitFor({state:'hidden'})
    }
    await page.waitForFunction(([el,last])=>el.getAttribute('viewBox')!==last,[await canvas.elementHandle(),changed])
    const result = await view()
    if (focused !== undefined) assert.equal(result,focused)
    focused = result
  }
  const modes=['body','face','vertex','edge']
  const modeButton=id=>solid.locator(`button[data-roving="${id}"]`)
  const frame=solid.getByRole('button',{name:'Рамка',exact:true}).last()
  await modeButton('body').click()
  for(const method of ['pointer','keyboard']) {
    await page.getByRole('button',{name:'Команды',exact:true}).click()
    if(method==='pointer') await page.locator('[data-command-id="box-select"]').click()
    else {await search.fill('Box select'); await search.press('Enter')}
    assert.equal(await frame.getAttribute('aria-pressed'),'true')
    for(let i=1;i<=modes.length;i++){
      const id=modes[i%modes.length], button=modeButton(id)
      if(method==='pointer') await button.click()
      else await modeButton(modes[i-1]).press('ArrowRight')
      assert.equal(await frame.getAttribute('aria-pressed'),'false')
      for(const candidate of modes){
        assert.equal(await modeButton(candidate).getAttribute('aria-pressed'),String(candidate===id))
        assert.equal(await modeButton(candidate).getAttribute('tabindex'),candidate===id?'0':'-1')
      }
      if(method==='keyboard')assert.ok(await button.evaluate(el=>el===document.activeElement))
      const faces=solid.getByRole('combobox',{name:'Выбрать грань',exact:true})
      if(id==='face'){
        await faces.waitFor()
        await page.waitForFunction(el=>!el.disabled && el.options.length>1,await faces.elementHandle())
        if(method==='keyboard'){await faces.focus();await faces.press('Home');await faces.press('ArrowDown')}
        else await faces.selectOption('0')
        assert.equal(await faces.inputValue(),'0')
      }else assert.equal(await faces.count(),0)
    }
  }
  const picked={}
  for(const [mode,selector,attribute] of [
    ['vertex','[data-mesh-vertex]','data-mesh-vertex'],
    ['edge','[data-topology-edge]','data-topology-edge'],
  ]){
    await modeButton(mode).click()
    const handles=canvas.locator(selector)
    await handles.first().waitFor()
    const targets=await handles.evaluateAll((els,attr)=>els.flatMap(el=>{
      const p=el.tagName==='circle'?new DOMPoint(el.cx.baseVal.value,el.cy.baseVal.value):el.getPointAtLength(el.getTotalLength()/2)
      const point=p.matrixTransform(el.getScreenCTM())
      return document.elementFromPoint(point.x,point.y)===el?[{id:el.getAttribute(attr),x:point.x,y:point.y}]:[]
    }),attribute)
    assert.ok(targets.length>=2,mode+' needs two distinct visible targets')
    const [first,second]=targets
    const target=t=>canvas.locator(`[${attribute}="${t.id}"]`)
    await page.mouse.click(first.x,first.y)
    assert.equal(await target(first).getAttribute('aria-pressed'),'true')
    await target(second).press('Shift+Enter')
    assert.equal(await target(first).getAttribute('aria-pressed'),'true')
    assert.equal(await target(second).getAttribute('aria-pressed'),'true')
    await target(first).press('Shift+Space')
    assert.equal(await target(first).getAttribute('aria-pressed'),'false')
    assert.equal(await target(second).getAttribute('aria-pressed'),'true')
    picked[mode]=[first.id,second.id]
  }
  assert.deepEqual(await exportDoc('after.json'), before)
  assert.deepEqual(errors, [])
  const report = {
    browser: browser.version(),
    scope: 'Palette navigation, disabled activation and focus-selection execution on one selected mesh body',
    picked,
    selectionModes: { methods: ['pointer','keyboard'], modes, faceSelected: 0, boxSelectCleared: true },
    focusSelection: { methods: ['pointer','keyboard','shortcut'], viewBox: focused },
    options: count,
    pointerVisited: count,
    keyboardVisited: visited.size,
    disabledExplained: rows.filter(r => r.disabled).length,
    documentUnchanged: true,
    rows,
  }
  await writeFile(path.join(directory, 'palette-navigation.json'), JSON.stringify(report, null, 2))
  console.log({
    options: count,
    pointerVisited: count,
    keyboardVisited: visited.size,
    disabledExplained: report.disabledExplained,
  })
} catch (error) {
  console.error('Page errors:', errors)
  if (page) {
    await page.screenshot({ path: path.join(directory, 'failure.png') }).catch(() => {})
    await writeFile(
      path.join(directory, 'failure.txt'),
      await page
        .locator('body')
        .innerText()
        .catch(() => ''),
    )
  }
  throw error
} finally {
  await browser?.close()
}
