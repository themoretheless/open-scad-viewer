// Run against the same served package used to generate the preview fixture.
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { brotliDecompressSync } from 'node:zlib'
import { verifyPackedWasmChunk } from './verify-packed-wasm.mjs'
import { readFile, writeFile } from 'node:fs/promises'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'

const [url, fixture, bodyEdge, stepOutput] = process.argv.slice(2)
let fixtureBytes = await readFile(fixture)
if (fixture.endsWith('.jsonl.br')) {
  const digest = process.env.CAD_FIXTURE_SHA256
  assert.match(digest ?? '', /^[0-9a-f]{64}$/, 'Provide CAD_FIXTURE_SHA256 for a history archive')
  const record = brotliDecompressSync(fixtureBytes)
    .toString('utf8')
    .trimEnd()
    .split('\n')
    .map(line => JSON.parse(line))
    .find(row => row.sha256 === digest)
  assert.ok(record, 'Document missing from the history archive')
  fixtureBytes = Buffer.from(record.json, 'utf8')
  assert.equal(createHash('sha256').update(fixtureBytes).digest('hex'), digest)
}
const source = JSON.parse(fixtureBytes.toString('utf8'))
const { playwright } = await loadQualificationPlaywrightPackage()
const browser = await playwright.chromium.launch({ headless: true })
const page = await browser.newPage({ viewport: { width: 1440, height: 1000 }, acceptDownloads: true })
const packageWasm =
  process.env.CAD_EXPECTED_GEOMETRY_WASM ?? (bodyEdge !== undefined ? 'public/wasm/geometry-kernel.wasm' : undefined)
const geometryPaths = new Set()
const expected = packageWasm ? await readFile(packageWasm) : null
if (expected)
  await page.context().route(/\/(?:geometry-kernel-bytes-[^/]+\.js|wasm\/geometry-kernel\.wasm)$/, async route => {
    const response = await route.fetch()
    const pathname = new URL(response.url()).pathname
    assert.ok(response.ok(), pathname)
    const body = await response.body()
    if (pathname.endsWith('.wasm')) assert.ok(body.equals(expected), 'Served geometry differs')
    else verifyPackedWasmChunk(body.toString('utf8'), expected, 'Browser geometry')
    geometryPaths.add(pathname)
    await route.fulfill({ response, body })
  })
page.on('pageerror', error => console.error('Page error', error.message))
page.on('console', message => {
  if (message.type() === 'error') console.error(message.text())
})
try {
  await page.addInitScript(() => {
    const gate = (window.previewReplyGate = { armed: false, release: null })
    const NativeWorker = window.Worker
    window.Worker = class extends NativeWorker {
      constructor(...args) {
        super(...args)
        this.addEventListener('message', event => {
          if (!gate.armed || event.data?.kind !== 'bodyEdit' || event.data.ok !== true) return
          const deliver = this.onmessage
          if (!deliver) return
          event.stopImmediatePropagation()
          gate.armed = false
          gate.release = () => {
            gate.release = null
            deliver.call(this, event)
          }
        })
      }
    }
  })
  if (process.argv.includes('--rounded-rim-preview') || process.argv.includes('--rounded-rim-body'))
    await page.addInitScript(() => {
      const Base = window.Worker
      window.Worker = class extends Base {
        constructor(...args) {
          super(...args)
          this.rimRequests = new Map()
          this.addEventListener('message', ({ data }) => {
            const request = this.rimRequests.get(data?.id)
            if (!request || data.kind !== 'bodyEdit') return
            this.rimRequests.delete(data.id)
            const body = data.result?.bodies?.find(item => item.id === request.id)
            window.rimPreviewReply = {
              ok: data.ok,
              error: data.error,
              edges: request.edges,
              body: body?.id,
              patches: body?.brep?.faces?.filter(face => face.surface.degreeV === 4).length,
              positionCoordinateCount: body?.mesh?.positions?.length,
            }
          })
        }
        postMessage(message, ...args) {
          const options = message?.job?.options
          if (
            message?.job?.kind === 'bodyEdit' &&
            ['rounded-rim-g2-preview', 'rounded-rim-g2-body'].includes(options?.filletMode)
          )
            this.rimRequests.set(message.id, { id: options.id, edges: options.edges })
          return super.postMessage(message, ...args)
        }
      }
    })
  const timingFile = process.env.CAD_PREVIEW_TIMING_OUTPUT
  if (timingFile)
    await page.context().route(/\/mainSolid\.worker-[^/]+\.js$/, async route => {
      const response = await route.fetch()
      assert.ok(response.ok())
      // Install at the worker entry point for this measured run only. Window and
      // worker clocks have different origins, so transmit absolute timestamps.
      const trace = () => {
        const arrivals = new Map()
        self.addEventListener(
          'message',
          event => {
            if (event.data?.traceTiming) arrivals.set(event.data.id, performance.timeOrigin + performance.now())
          },
          { capture: true },
        )
        const send = self.postMessage.bind(self)
        self.postMessage = (message, ...args) => {
          if (message?.timing && arrivals.has(message.id)) {
            message.timing.workerEnteredAt = arrivals.get(message.id)
            arrivals.delete(message.id)
            message.timing.workerPostingAt = performance.timeOrigin + performance.now()
          }
          return send(message, ...args)
        }
      }
      await route.fulfill({ response, body: '(' + trace.toString() + ')();\n' + (await response.text()) })
    })
  if (timingFile)
    await page.addInitScript(() => {
      Object.defineProperty(navigator, 'gpu', { value: undefined })
      const BaseWorker = window.Worker
      window.Worker = class extends BaseWorker {
        postMessage(message, ...args) {
          const sample = window.activePreviewTiming
          if (sample && message.job?.kind === 'bodyEdit' && sample.sent === undefined) {
            sample.origin = performance.timeOrigin
            sample.sent = performance.now()
            const receive = event => {
              if (event.data?.id !== message.id || event.data.kind !== 'bodyEdit' || !('ok' in event.data)) return
              this.removeEventListener('message', receive)
              sample.received = performance.now()
              sample.worker = event.data.timing
            }
            this.addEventListener('message', receive)
            message = { ...message, traceTiming: true }
          }
          return super.postMessage(message, ...args)
        }
      }
    })
  await page.goto(url)
  const solidMode = page.getByRole('button', { name: 'Solid', exact: true })
  await solidMode.waitFor()
  if ((await solidMode.getAttribute('aria-pressed')) !== 'true') await solidMode.click()
  const sourceToggle = page.getByRole('button', { name: 'Исходный код', exact: true })
  if ((await sourceToggle.getAttribute('aria-pressed')) === 'true') await sourceToggle.click()
  const solid = page.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
  const files = page.locator('#solid-topbar-slot details.file-menu')
  const menu = files.locator('summary[title="Файл"]')
  const button = name => solid.getByRole('button', { name, exact: true })
  async function exportDocument() {
    await menu.click()
    const download = page.waitForEvent('download')
    await files.getByRole('button', { name: 'Скачать проект JSON', exact: true }).click()
    const file = await (await download).path()
    if (await menu.evaluate(e => e.parentElement.open)) await menu.click()
    return JSON.parse(await readFile(file, 'utf8'))
  }
  await menu.click()
  await files
    .locator('input[accept=".json,application/json"]')
    .setInputFiles({ name: 'source.json', mimeType: 'application/json', buffer: fixtureBytes })
  await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
  await button(source.bodies[0].name).click()
  async function command(name) {
    await page.getByRole('button', { name: 'Команды', exact: true }).click()
    const search = page.getByRole('combobox', { name: 'Search commands / Поиск команд' })
    await search.fill(name)
    await search.press('Enter')
  }
  const withBoolean = bodyEdge !== undefined && source.bodies.length === 2
  if (withBoolean) {
    const tool = button(source.bodies[1].name)
    await tool.click({ modifiers: ['Shift'] })
    await command('Union bodies')
    await tool.waitFor({ state: 'detached' })
    await button(source.bodies[0].name).click()
    await command('Transform selection')
    await solid.getByLabel('X', { exact: true }).fill('1 mm')
    await button('Готово · Enter').click()
    await button(source.bodies[0].name).click()
  }
  const before = await exportDocument()
  if (withBoolean) assert.equal(before.bodies.length, 1)
  await button('Рёбра').click()
  const model = before.bodies[0].brep
  const index =
    bodyEdge !== undefined
      ? Number(bodyEdge)
      : model.edges.findIndex(e => e.curve.degree === 3 && e.curve.controlPoints.every(p => p[2] === 26))
  assert.ok(index >= 0)
  const selectedEdge = solid.locator(`[data-topology-edge="${model.topologyIds.edges[index]}"]`)
  if (withBoolean) {
    const point = await selectedEdge.evaluate(edge => {
      for (const t of [0.5, 0.25, 0.75, 0.1, 0.9]) {
        const p = edge.getPointAtLength(edge.getTotalLength() * t).matrixTransform(edge.getScreenCTM())
        if (document.elementFromPoint(p.x, p.y) === edge) return { x: p.x, y: p.y }
      }
      throw Error('Selected edge is occluded in the current view')
    })
    await page.mouse.click(point.x, point.y)
    assert.equal(await selectedEdge.getAttribute('aria-pressed'), 'true')
  } else {
    await selectedEdge.focus()
    await page.keyboard.press('Enter')
  }
  await command('Скруглить 3D')
  if (process.argv.includes('--rounded-rim-preview') || process.argv.includes('--rounded-rim-body')) {
    const commit = process.argv.includes('--rounded-rim-body')
    await solid
      .getByLabel('Тип скругления', { exact: true })
      .selectOption(commit ? 'rounded-rim-g2-body' : 'rounded-rim-g2-preview')
    await page.waitForFunction(() => window.rimPreviewReply !== undefined)
    const receipt = await page.evaluate(() => window.rimPreviewReply)
    assert.equal(receipt.ok, true, JSON.stringify(receipt.error))
    assert.deepEqual(receipt.edges, [index])
    assert.equal(receipt.body, before.bodies[0].id)
    assert.equal(receipt.patches, 4)
    assert.ok(receipt.positionCoordinateCount > 0)
    const polygons = solid.locator('[data-preview-body]').filter({ visible: true })
    await page.waitForFunction(
      id =>
        [...document.querySelectorAll('[data-preview-body]')].some(
          el => el.getAttribute('data-preview-body') === id && el.points?.numberOfItems >= 3,
        ),
      receipt.body,
    )
    assert.ok((await polygons.count()) > 0)
    assert.equal(await solid.locator('[data-field="radius"]').count(), 0)
    if (commit) {
      await button('Готово · Enter').click()
      await solid.getByLabel('Тип скругления', { exact: true }).waitFor({ state: 'detached' })
      const after = await exportDocument()
      const edited = after.bodies.find(body => body.id === receipt.body)
      const previous = before.bodies.find(body => body.id === receipt.body)
      assert.equal(after.bodies.length, before.bodies.length)
      assert.deepEqual(
        after.bodies.filter(body => body.id !== receipt.body),
        before.bodies.filter(body => body.id !== receipt.body),
      )
      for (const key of ['vertices', 'loops', 'shells', 'bodies'])
        assert.deepEqual(edited.brep[key], previous.brep[key], key)
      // Older history records predate these two optional collections.
      const canonicalIds = ids => ({ localTolerancesMm: {}, sewedEdges: [], ...ids })
      assert.deepEqual(canonicalIds(edited.brep.topologyIds), canonicalIds(previous.brep.topologyIds))
      const changedFaces = edited.brep.faces.flatMap((face, i) =>
        face.surface.degreeV !== previous.brep.faces[i].surface.degreeV ? [i] : [],
      )
      assert.equal(changedFaces.length, 4)
      for (const i of changedFaces) {
        assert.equal(previous.brep.faces[i].surface.degreeV, 2)
        assert.equal(edited.brep.faces[i].surface.degreeV, 4)
      }
      for (const [i, face] of edited.brep.faces.entries())
        if (!changedFaces.includes(i)) assert.deepEqual(face, previous.brep.faces[i], 'Untouched support ' + i)
      const changedEdges = edited.brep.edges.flatMap((edge, i) =>
        edge.curve.degree !== previous.brep.edges[i].curve.degree ? [i] : [],
      )
      assert.equal(changedEdges.length, 4)
      for (const [i, edge] of edited.brep.edges.entries()) {
        if (changedEdges.includes(i)) {
          assert.equal(edge.curve.degree, 4)
          assert.deepEqual(edge.vertices, previous.brep.edges[i].vertices)
        } else assert.deepEqual(edge, previous.brep.edges[i], 'Untouched edge ' + i)
      }
      const bar = page.locator('#solid-topbar-slot')
      await bar.getByRole('button', { name: '↶', exact: true }).click()
      assert.deepEqual(await exportDocument(), before)
      await bar.getByRole('button', { name: '↷', exact: true }).click()
      assert.deepEqual(await exportDocument(), after)
      await bar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
      await page.reload()
      await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
      await button(source.bodies[0].name).click()
      assert.deepEqual(await exportDocument(), after)
      await menu.click()
      const download = page.waitForEvent('download')
      await files.getByRole('button', { name: 'STEP выбранного тела · текущая геометрия', exact: true }).click()
      await (await download).saveAs(stepOutput)
      assert.ok(geometryPaths.size)
      console.log(
        JSON.stringify({
          receipt,
          changedFaces,
          changedEdges,
          undo: true,
          redo: true,
          reload: true,
          wasmSha256: createHash('sha256').update(expected).digest('hex'),
        }),
      )
    } else {
      assert.ok(await button('Готово · Enter').isDisabled())
      await page.keyboard.press('Escape')
      await solid.getByLabel('Тип скругления', { exact: true }).waitFor({ state: 'detached' })
      assert.deepEqual(await exportDocument(), before)
      assert.ok(geometryPaths.size)
      console.log(
        JSON.stringify({
          receipt,
          wasmSha256: createHash('sha256').update(expected).digest('hex'),
          geometryPaths: [...geometryPaths],
          escapePreservesDocument: true,
          applyDisabled: true,
        }),
      )
    }
  } else if (bodyEdge !== undefined) {
    await solid.getByLabel('Тип скругления', { exact: true }).selectOption('open-rim-g2-body')
    const a = solid.getByLabel('Отступ A, мм', { exact: true })
    const b = solid.getByLabel('Отступ B, мм', { exact: true })
    await a.fill('1 mm')
    await b.fill('1000 mm')
    const retryBody = button('Повторить вычисление')
    const setbackError = solid.getByText(/Отступ достигает соседней вершины/).first()
    await retryBody.click()
    await setbackError.waitFor()
    if (withBoolean) {
      const point = await selectedEdge.evaluate(edge => {
        const errors = [...edge.ownerSVGElement.querySelectorAll('[data-topology-edge]')].filter(
          e => getComputedStyle(e).stroke === 'rgb(248, 113, 113)',
        )
        if (errors.length !== 1 || errors[0] !== edge) throw Error('Unexpected highlighted topology edge')
        for (const t of [0.5, 0.25, 0.75, 0.1, 0.9]) {
          const p = edge.getPointAtLength(edge.getTotalLength() * t).matrixTransform(edge.getScreenCTM())
          if (document.elementFromPoint(p.x, p.y) === edge) return { x: Math.floor(p.x), y: Math.floor(p.y) }
        }
        throw Error('The highlighted edge is hidden')
      })
      const clip = await page.screenshot({ clip: { ...point, width: 1, height: 1 } })
      const color = await page.evaluate(
        async bytes => {
          const bitmap = await createImageBitmap(new Blob([new Uint8Array(bytes)], { type: 'image/png' }))
          const ctx = new OffscreenCanvas(1, 1).getContext('2d')
          ctx.drawImage(bitmap, 0, 0)
          return [...ctx.getImageData(0, 0, 1, 1).data]
        },
        [...clip],
      )
      assert.deepEqual(color, [248, 113, 113, 255], 'Visible error color at the picked edge')
    }
    await page.evaluate(() => {
      window.previewReplyGate.armed = true
    })
    await b.fill('1.25 mm')
    await page.waitForFunction(() => typeof window.previewReplyGate.release === 'function')
    await b.fill('1000 mm')
    await setbackError.waitFor()
    await page.evaluate(async () => {
      window.previewReplyGate.release()
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
    })
    assert.ok(await setbackError.isVisible())
    assert.ok(await button('Готово · Enter').isDisabled())
    if (withBoolean) {
      await page.evaluate(() => {
        window.previewReplyGate.armed = true
      })
      await b.fill('1.4 mm')
      await page.waitForFunction(() => typeof window.previewReplyGate.release === 'function')
      await page.keyboard.press('Escape')
      await a.waitFor({ state: 'detached' })
      await page.evaluate(async () => {
        window.previewReplyGate.release()
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
      })
      assert.deepEqual(await exportDocument(), before)
      await command('Скруглить 3D')
      await solid.getByLabel('Тип скругления', { exact: true }).selectOption('open-rim-g2-body')
      await a.fill('1 mm')
    }
    await b.fill('1.5 mm')
    await button('Готово · Enter').click()
    await a.waitFor({ state: 'detached' })
    const after = await exportDocument()
    assert.equal(after.bodies[0].id, before.bodies[0].id)
    assert.equal(after.bodies[0].brep.faces.length, model.faces.length + 1)
    const bar = page.locator('#solid-topbar-slot')
    await bar.getByRole('button', { name: '↶', exact: true }).click()
    assert.deepEqual(await exportDocument(), before)
    await bar.getByRole('button', { name: '↷', exact: true }).click()
    assert.deepEqual(await exportDocument(), after)
    await bar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
    await page.reload()
    await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
    await button(source.bodies[0].name).click()
    assert.deepEqual(await exportDocument(), after)
    if (stepOutput) {
      await menu.click()
      const download = page.waitForEvent('download')
      await files.getByRole('button', { name: 'STEP выбранного тела · текущая геометрия', exact: true }).click()
      await (await download).saveAs(stepOutput)
    }
    assert.ok(geometryPaths.size, 'No served geometry artifact was verified during the body command')
    console.log('Sewn G2 bracket applied, undone, redone and restored after reload.', {
      sha256: createHash('sha256').update(expected).digest('hex'),
      paths: [...geometryPaths],
    })
  } else {
    await solid.getByLabel('Тип скругления', { exact: true }).selectOption('open-rim-g2-preview')
    const field = solid.getByLabel('Отступ, мм', { exact: true })
    const overlay = solid.locator('[data-preview-body]:not([data-preview-body="bracket"])').first()
    await field.fill('1 mm')
    await overlay.waitFor({ state: 'attached' })
    assert.ok(await button('Готово · Enter').isDisabled())
    await field.fill('5 mm')
    const retry = button('Повторить вычисление')
    await retry.waitFor()
    await overlay.waitFor({ state: 'detached' })
    await retry.click()
    await solid
      .getByText(/Отступ достигает соседней вершины/)
      .first()
      .waitFor()
    await field.fill('1 mm')
    await overlay.waitFor({ state: 'attached' })
    if (timingFile) {
      const samples = []
      for (let i = 0; i < 12; i++) {
        await field.fill('5 mm')
        await retry.waitFor()
        await overlay.waitFor({ state: 'detached' })
        await field.evaluate(input => {
          input.addEventListener(
            'input',
            () => {
              const sample = (window.activePreviewTiming = { input: performance.now() })
              const observer = new MutationObserver(() => {
                const polygon = document.querySelector('polygon[data-preview-body]:not([data-preview-body="bracket"])')
                if (
                  !polygon ||
                  !polygon.points.length ||
                  !polygon.getBoundingClientRect().width ||
                  ['transparent', 'none', 'rgba(0, 0, 0, 0)'].includes(getComputedStyle(polygon).fill)
                )
                  return
                observer.disconnect()
                requestAnimationFrame(() =>
                  requestAnimationFrame(() => {
                    sample.frame = performance.now()
                  }),
                )
              })
              observer.observe(document.querySelector('.direct-workspace'), {
                subtree: true,
                attributes: true,
                childList: true,
              })
            },
            { once: true, capture: true },
          )
        })
        const setbackMm = 1 + (i % 3) / 10
        await field.fill(setbackMm + ' mm')
        await page.waitForFunction(() => window.activePreviewTiming?.frame !== undefined)
        const sample = await page.evaluate(() => {
          const result = window.activePreviewTiming
          window.activePreviewTiming = null
          return result
        })
        assert.ok(sample.input <= sample.sent && sample.sent <= sample.received && sample.received <= sample.frame)
        assert.ok(Number.isFinite(sample.worker.executeMs))
        const { workerEnteredAt, workerPostingAt, ...worker } = sample.worker
        assert.ok(Number.isFinite(workerEnteredAt) && workerPostingAt >= workerEnteredAt)
        const dispatchToWorkerMs = workerEnteredAt - (sample.origin + sample.sent)
        const workerToUiMs = sample.origin + sample.received - workerPostingAt
        assert.ok(dispatchToWorkerMs >= -1 && workerToUiMs >= -1, 'Window and worker clocks must align')
        samples.push({
          dispatchToWorkerMs,
          workerElapsedMs: workerPostingAt - workerEnteredAt,
          workerToUiMs,
          setbackMm,
          inputToFrameMs: sample.frame - sample.input,
          inputToSendMs: sample.sent - sample.input,
          roundTripMs: sample.received - sample.sent,
          replyToFrameMs: sample.frame - sample.received,
          worker,
        })
      }
      let geometry
      if (expected) {
        assert.ok(geometryPaths.size, 'Preview did not request a geometry artifact')
        geometry = { sha256: createHash('sha256').update(expected).digest('hex'), paths: [...geometryPaths] }
      }
      await writeFile(
        timingFile,
        JSON.stringify(
          {
            browser: browser.version(),
            renderer: 'CPU/SVG',
            geometry,
            scope:
              'Warm invalid-to-valid setback changes, through two animation frame callbacks after a filled preview polygon appears.',
            samples,
          },
          null,
          2,
        ) + '\n',
      )
    }
    async function holdValidReply(value) {
      await page.evaluate(() => {
        window.previewReplyGate.armed = true
      })
      await field.fill(value)
      await page.waitForFunction(() => typeof window.previewReplyGate.release === 'function')
    }
    async function deliverLateReply() {
      await page.evaluate(async () => {
        window.previewReplyGate.release()
        await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)))
      })
    }
    await holdValidReply('1.1 mm')
    await field.fill('5 mm')
    await retry.waitFor()
    await deliverLateReply()
    assert.equal(await overlay.count(), 0)
    assert.ok(await retry.isVisible())
    await holdValidReply('1.2 mm')
    await page.keyboard.press('Escape')
    await field.waitFor({ state: 'detached' })
    await deliverLateReply()
    await overlay.waitFor({ state: 'detached' })
    assert.deepEqual(await exportDocument(), before)
    console.log(
      'Open G2 strip rendered, invalid setback refused, retry and recovery completed, late results after replacement and Escape preserved the scene and document.',
    )
  }
} catch (error) {
  console.error(
    await page.locator('.direct-workspace').evaluateAll(elements =>
      elements.map(el => ({
        display: getComputedStyle(el).display,
        menus: [...el.querySelectorAll('summary')].map(x => x.title),
        parent: el.parentElement.className,
      })),
    ),
  )
  console.error((await page.locator('body').innerText()).slice(0, 4500))
  throw error
} finally {
  await page.context().unrouteAll({ behavior: 'wait' })
  await browser.close()
}
