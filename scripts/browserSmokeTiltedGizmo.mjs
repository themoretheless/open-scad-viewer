// C6: a mouse drag along a tilted CPlane arm lands on whole grid steps of that arm.
import assert from 'node:assert/strict'
import { solidUi } from './browserSmokeControlModels.mjs'

export async function dragTiltedGizmo({ browser, origin, errors }) {
  const context = await browser.newContext({
    viewport: { width: 1440, height: 900 },
    reducedMotion: 'reduce',
    locale: 'ru-RU',
  })
  try {
    const page = await context.newPage()
    page.on('pageerror', error => errors.push(`tilted gizmo: ${error.stack ?? error}`))
    const ui = solidUi(page)
    await page.goto(`${origin}/?renderSeam=recording`)
    await ui.solid.waitFor({ timeout: 20000 })
    await ui.ready()
    await ui.edit('rectangle', () => ui.rectangle(0, 0, 10, 10))
    const [sketch] = await ui.names()
    await page.keyboard.press('Escape')
    await ui.pick(sketch)
    await ui.edit('extrude', () => ui.extrude(10))
    await page.keyboard.press('Escape')
    const body = (await ui.names()).find(name => name !== sketch)
    await ui.pick(body)
    await ui.tab('Свойства')
    await ui.edit('turn the body by 30°', async () => {
      await ui.input('Поворот Z', '30')
      await ui.button('Применить')
    })

    const faces = ui.solid.getByRole('combobox', { name: 'Выбрать грань', exact: true })
    // Face centres in millimetres, as the face list prints them.
    const centres = async () => {
      await ui.solid.getByRole('button', { name: 'Грани', exact: true }).click()
      await faces.locator('option', { hasText: 'mm' }).first().waitFor({ state: 'attached' })
      const labels = await faces.locator('option', { hasText: 'mm' }).allTextContents()
      return labels.map(label => ({
        label,
        point: label
          .match(/(-?[\d.]+), (-?[\d.]+), (-?[\d.]+) mm/)
          .slice(1)
          .map(Number),
      }))
    }
    const before = await centres()
    const middle = [0, 1, 2].map(k => before.reduce((sum, face) => sum + face.point[k], 0) / before.length)
    const side = before.find(face => Math.abs(face.point[2] - middle[2]) < 0.01)
    const normal = side.point.map((v, k) => (v - middle[k]) / 5)
    assert.ok(Math.abs(normal[0]) > 0.4 && Math.abs(normal[1]) > 0.4, `the side face is tilted: ${normal}`)
    await faces.selectOption({ label: side.label })
    await ui.button('CPlane по грани')
    await ui.solid.getByRole('combobox', { name: 'Система координат', exact: true }).selectOption('cplane')
    await ui.solid.getByRole('button', { name: 'Тела', exact: true }).click()

    // The Z arm of a face CPlane is the face normal.
    const arm = ui.solid.locator('g[data-body-overlay] g', { has: page.locator('text', { hasText: /^Z$/ }) }).last()
    const tip = await arm.locator('circle').boundingBox()
    const line = await arm.locator('line').evaluate(element => {
      const matrix = element.getScreenCTM()
      return ['1', '2'].map(end => {
        const p = new DOMPoint(+element.getAttribute(`x${end}`), +element.getAttribute(`y${end}`)).matrixTransform(
          matrix,
        )
        return [p.x, p.y]
      })
    })
    const [x, y] = [tip.x + tip.width / 2, tip.y + tip.height / 2]
    await ui.edit('drag the tilted arm', async () => {
      await page.mouse.move(x, y)
      await page.mouse.down()
      for (const t of [0.4, 0.9, 1.7])
        await page.mouse.move(x + (line[1][0] - line[0][0]) * t, y + (line[1][1] - line[0][1]) * t)
      await page.mouse.up()
    })
    const after = await centres()
    const moved = [0, 1, 2].map(k => after.reduce((sum, face) => sum + face.point[k], 0) / after.length - middle[k])
    const distance = moved.reduce((sum, v, k) => sum + v * normal[k], 0)
    assert.ok(Math.abs(distance) > 5, `the body moved: ${moved}`)
    assert.ok(Math.abs(distance / 10 - Math.round(distance / 10)) < 0.002, `whole 10 mm grid steps: ${distance}`)
    moved.forEach((v, k) => assert.ok(Math.abs(v - normal[k] * distance) < 0.02, `along the arm only: ${moved}`))
    return { normal, distance }
  } finally {
    await context.close()
  }
}
