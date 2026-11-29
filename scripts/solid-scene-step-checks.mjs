import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { readFile, writeFile } from 'node:fs/promises'
import path from 'node:path'

export async function openSolid(page, solid) {
  if (!(await solid.isVisible())) await page.getByRole('button', { name: 'Solid', exact: true }).click()
  await solid.waitFor()
}

export async function checkNestedStepQuarterTurn({
  page,
  solid,
  topbar,
  activate,
  menu,
  download,
  directory,
  moved,
  linkedId,
}) {
  if (await menu.evaluate(element => element.parentElement.open)) await activate(menu)
  await activate(solid.getByRole('tab', { name: 'Сцена', exact: true }))
  await activate(solid.getByRole('button', { name: 'Активная группа: Группа 2', exact: true }))
  const panel = solid.getByText('Иерархия и преобразование группы', { exact: true })
  if (await panel.evaluate(element => !element.parentElement.open)) await activate(panel)
  const scaled = process.argv.includes('--nested-scale')
  const scale = scaled ? 2 : 1
  await solid.getByLabel('Сдвиг группы X', { exact: true }).fill(scaled ? '4' : '0')
  await solid.getByLabel('Сдвиг группы Y', { exact: true }).fill(scaled ? '3' : '0')
  await solid.getByText('Масштаб группы', { exact: true }).locator('input').fill(String(scale))
  await solid.getByText('Поворот группы Z, °', { exact: true }).locator('input').fill('90')
  await activate(solid.getByRole('button', { name: 'Преобразовать группу', exact: true }))

  const source = moved.bodies.find(body => !body.instance)
  const center = [0, 1, 2].map(axis => {
    const values = source.brep.vertices.map(vertex => vertex.point[axis])
    return (Math.min(...values) + Math.max(...values)) / 2
  })
  // Rotating the translated copy about its own center fixes its center in world space.
  const [x, y, z] = center
  const expected = [
    [0, -scale, 0, 10 + x + scale * y + (scaled ? 4 : 0)],
    [scale, 0, 0, y - scale * x + (scaled ? 3 : 0)],
    [0, 0, scale, (1 - scale) * z],
  ]
  let rotated
  for (let attempt = 0; attempt < 10; attempt++) {
    rotated = await download('Скачать проект JSON', 'instance-nested-rotated.json')
    if (Math.abs(rotated.bodies.find(body => body.id === linkedId)?.instance?.matrix[0][1] + scale) < 1e-9) break
    await new Promise(resolve => setTimeout(resolve, 500))
  }
  const actual = rotated.bodies.find(body => body.id === linkedId).instance.matrix
  expected.forEach((row, i) => row.forEach((value, j) => assert.ok(Math.abs(value - actual[i][j]) < 1e-9)))
  const group = rotated.groups.find(group => group.name === 'Группа 2')
  const groupExpected = expected.map(row => [...row.slice(0, 3), row[3] - 7 * row[0]])
  groupExpected.forEach((row, i) => row.forEach((value, j) => assert.ok(Math.abs(value - group.matrix[i][j]) < 1e-9)))
  assert.deepEqual(
    rotated.bodies.find(body => !body.instance),
    source,
  )
  await writeFile(path.join(directory, 'expected-rotation.json'), JSON.stringify(expected) + '\n')
  if (await menu.evaluate(element => element.parentElement.open)) await activate(menu)
  await activate(topbar.getByRole('button', { name: '↶', exact: true }))
  assert.deepEqual(await download('Скачать проект JSON', 'instance-nested-rotation-undone.json'), moved)
  if (await menu.evaluate(element => element.parentElement.open)) await activate(menu)
  await activate(topbar.getByRole('button', { name: '↷', exact: true }))
  assert.deepEqual(await download('Скачать проект JSON', 'instance-nested-rotation-redone.json'), rotated)
  await topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
  await page.reload()
  await openSolid(page, solid)
  assert.deepEqual(await download('Скачать проект JSON', 'instance-nested-rotation-reloaded.json'), rotated)
  await download(
    'STEP сборки · тела и группы',
    scaled ? 'instance-nested-scaled.step' : 'instance-nested-rotated.step',
    false,
  )
}

export async function serveSolidStepDist(root) {
  const server = createServer(async (req, res) => {
    try {
      const url = new URL(req.url, 'http://localhost')
      if (url.pathname === '/favicon.ico' || url.pathname === '/__openscada/mcp-editor') {
        res.writeHead(204).end()
        return
      }
      const file = path.resolve(root, '.' + (url.pathname === '/' ? '/index.html' : decodeURIComponent(url.pathname)))
      if (!file.startsWith(root + path.sep)) {
        res.writeHead(403).end()
        return
      }
      res.setHeader(
        'Content-Type',
        file.endsWith('.html')
          ? 'text/html'
          : file.endsWith('.js')
            ? 'text/javascript'
            : file.endsWith('.css')
              ? 'text/css'
              : file.endsWith('.wasm')
                ? 'application/wasm'
                : 'application/octet-stream',
      )
      res.end(await readFile(file))
    } catch {
      res.writeHead(404).end()
    }
  })
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve))
  return server
}
