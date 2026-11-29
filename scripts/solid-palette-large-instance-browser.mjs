import assert from 'node:assert/strict'

async function measureOrbit({ page, solid, measureGpu, verifySvg, ready }) {
  let orbit
  if (measureGpu || process.argv.includes('--measure-svg-orbit')) {
    assert.ok(verifySvg || measureGpu)
    const viewport = solid.locator('svg[aria-label="Холст тел 3D"]')
    const polygon = viewport.locator('polygon[data-body]').first()
    const canvas = solid.locator('canvas.gpu-layer')
    if (measureGpu) await canvas.waitFor({ state: 'visible' })
    const initialView = measureGpu ? await canvas.screenshot() : await polygon.getAttribute('points')
    const box = await viewport.boundingBox()
    const x = box.x + box.width / 2,
      y = box.y + box.height / 2
    await page.mouse.move(x, y)
    await page.mouse.down({ button: 'right' })
    await page.evaluate(() => {
      window.orbitTimes = []
      const tick = t => {
        window.orbitTimes.push(t)
        window.orbitFrame = requestAnimationFrame(tick)
      }
      window.orbitFrame = requestAnimationFrame(tick)
    })
    await page.mouse.move(x + 100, y + 40, { steps: 48 })
    await page.mouse.up({ button: 'right' })
    const times = await page.evaluate(() => {
      cancelAnimationFrame(window.orbitFrame)
      return window.orbitTimes
    })
    if (measureGpu) assert.ok(!(await canvas.screenshot()).equals(initialView), 'GPU view must change during orbit')
    else assert.notEqual(await polygon.getAttribute('points'), initialView)
    assert.ok(times.length >= 3)
    const intervals = times
      .slice(1)
      .map((t, i) => t - times[i])
      .sort((a, b) => a - b)
    const elapsed = times.at(-1) - times[0]
    const cdp = await page.context().newCDPSession(page)
    const heap = await cdp.send('Runtime.getHeapUsage')
    await cdp.detach()
    await page.reload()
    await ready()
    orbit = {
      renderer: measureGpu ? 'WebGPU' : 'SVG',
      inputSteps: 48,
      viewportPx: [box.width, box.height],
      elapsedMs: elapsed,
      animationFrameIntervals: intervals.length,
      meanAnimationFps: (1000 * intervals.length) / elapsed,
      p95IntervalMs: intervals[Math.ceil(intervals.length * 0.95) - 1],
      jsHeapUsedBytes: heap.usedSize,
    }
  }
  return orbit
}

async function verifyConcurrentRecovery({ page, detached, source, newPage, context, controls, selectPage, exportDoc }) {
  let concurrentRecovery
  if (process.argv.includes('--concurrent-recovery')) {
    const url = page.url()
    const rival = await newPage()
    await rival.goto(url)
    const saved = tab =>
      controls(tab).topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
    await saved(rival)
    const variant = name => ({
      ...detached,
      bodies: detached.bodies.map(b => (b.id === source.id ? { ...b, name } : b)),
    })
    async function importVariant(tab, doc) {
      const { menu, topbar } = controls(tab)
      if (!(await menu.evaluate(e => e.parentElement.open))) await menu.click()
      await topbar.locator('input[accept=".json,application/json"]').setInputFiles({
        name: 'edit.json',
        mimeType: 'application/json',
        buffer: Buffer.from(JSON.stringify(doc)),
      })
    }
    const first = variant('Source edit A'),
      second = variant('Source edit B')
    const queued = process.argv.includes('--queue-writers')
    if (queued) {
      const lock = await page.evaluate(() => {
        const key = ['scad-main-modeler-v1', 'scad-solid-modeler-v1'].find(k => localStorage.getItem(k))
        if (!key) throw Error('Missing saved draft')
        const name = 'solid-draft:' + key
        window.writerGate = navigator.locks.request(
          name,
          () =>
            new Promise(resolve => {
              window.releaseWriterGate = resolve
            }),
        )
        return name
      })
      await page.waitForFunction(() => typeof window.releaseWriterGate === 'function')
      const waitPending = count =>
        page.waitForFunction(
          async ({ lock, count }) => {
            const { pending } = await navigator.locks.query()
            return new Set(pending.filter(item => item.name === lock).map(item => item.clientId)).size === count
          },
          { lock, count },
        )
      try {
        await importVariant(page, first)
        await waitPending(1)
        await importVariant(rival, second)
        await waitPending(2)
      } finally {
        await page.evaluate(() => {
          window.releaseWriterGate()
          return window.writerGate
        })
      }
    } else {
      await importVariant(page, first)
      await saved(page)
      await importVariant(rival, second)
    }
    await saved(page)
    assert.deepEqual(await exportDoc('winner-1000.json'), first)
    await rival
      .getByText(/Документ изменён в другой вкладке/)
      .first()
      .waitFor()
    const original = page
    page = rival
    selectPage(page)
    assert.deepEqual(await exportDoc('conflicting-local-1000.json'), second)
    await rival.close()
    page = original
    selectPage(page)
    await page.reload()
    await saved(page)
    assert.deepEqual(await exportDoc('winner-recovered-1000.json'), first)
    for (const phase of ['before', 'after']) {
      const session = await context.newCDPSession(page)
      await session.send('Debugger.enable')
      await page.evaluate(phase => {
        const put = IDBObjectStore.prototype.put
        IDBObjectStore.prototype.put = function (...args) {
          if (this.name === 'heads') {
            /* eslint-disable no-debugger -- debugger pauses the page through CDP at the chosen IndexedDB write */
            if (phase === 'before') debugger
            else
              this.transaction.addEventListener(
                'complete',
                () => {
                  debugger
                },
                { once: true },
              )
            /* eslint-enable no-debugger */
          }
          return put.apply(this, args)
        }
      }, phase)
      const paused = new Promise(resolve => session.once('Debugger.paused', resolve))
      await importVariant(page, second)
      await paused
      const crashed = page.waitForEvent('crash')
      void session.send('Page.crash').catch(() => {})
      await crashed
      await page.close()
      page = await newPage()
      selectPage(page)
      await page.goto(url)
      await saved(page)
      assert.deepEqual(await exportDoc('crash-' + phase + '-write-1000.json'), phase === 'before' ? first : second)
    }
    concurrentRecovery = {
      twoDistinctWaitingWriters: queued,
      staleWriterPreservedLocally: true,
      publishedDocumentExact: true,
      crashBeforeHeadWriteExact: true,
      crashAfterHeadCommitExact: true,
    }
  }
  return concurrentRecovery
}

async function verifyIsolation({ page, solid, scene, instances, verifySvg, exportDoc, ready }) {
  const chosen = instances[41]
  await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
  const target = solid.getByRole('button', { name: chosen.name, exact: true })
  const list = solid.locator('.scene-list')
  for (let step = 0; step < 20 && !(await target.count()); step++) {
    await list.hover()
    await page.mouse.wheel(0, 300)
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
  }
  await target.click()
  const isolate = solid.getByRole('button', { name: 'Изолировать тела', exact: true })
  const drawnIds = async () =>
    solid
      .locator('svg polygon[data-body]')
      .evaluateAll(nodes =>
        [
          ...new Set(
            nodes
              .filter(node => getComputedStyle(node).display !== 'none' && node.points.numberOfItems >= 3)
              .map(node => node.getAttribute('data-body')),
          ),
        ].sort(),
      )
  const allIds = scene.bodies.map(body => body.id).sort()
  if (verifySvg) assert.deepEqual(await drawnIds(), allIds)
  const neighbor = instances[42]
  await solid.getByRole('button', { name: neighbor.name, exact: true }).click({ modifiers: ['Shift'] })
  const pair = [chosen.id, neighbor.id]
  await isolate.click()
  const preferences = () => page.evaluate(() => JSON.parse(localStorage.getItem('scad-solid-workspace-v1')))
  const finishIsolation = solid.getByRole('button', { name: 'Выйти из изоляции', exact: true })
  assert.equal(await finishIsolation.getAttribute('aria-pressed'), 'true')
  assert.deepEqual((await preferences()).isolated, [pair])
  if (verifySvg) assert.deepEqual(await drawnIds(), [...pair].sort())
  await target.click()
  await solid.getByRole('button', { name: 'Изолировать внутри', exact: true }).click()
  assert.deepEqual((await preferences()).isolated, [pair, [chosen.id]])
  if (verifySvg) assert.deepEqual(await drawnIds(), [chosen.id])
  assert.deepEqual(await exportDoc('isolated-1000.json'), scene)
  await page.reload()
  await ready()
  await finishIsolation.waitFor()
  assert.deepEqual((await preferences()).isolated, [pair, [chosen.id]])
  if (verifySvg) assert.deepEqual(await drawnIds(), [chosen.id])
  await finishIsolation.focus()
  await finishIsolation.press('Enter')
  assert.deepEqual((await preferences()).isolated, [pair])
  if (verifySvg) assert.deepEqual(await drawnIds(), [...pair].sort())
  await finishIsolation.focus()
  await finishIsolation.press('Enter')
  await isolate.waitFor()
  assert.deepEqual((await preferences()).isolated, [])
  if (verifySvg) assert.deepEqual(await drawnIds(), allIds)
  assert.deepEqual(await exportDoc('unisolated-1000.json'), scene)
  await solid.getByRole('tab', { name: 'Сцена', exact: true }).click()
  for (let step = 0; step < 20 && !(await target.count()); step++) {
    await list.hover()
    await page.mouse.wheel(0, 300)
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))))
  }
  await target.click()
  return { chosen, pair, allIds }
}

export async function verifyLargeInstance({
  page,
  solid,
  topbar,
  menu,
  before,
  ready,
  closeMenu,
  exportDoc,
  measureGpu,
  verifySvg,
  search,
  options,
  execute,
  context,
  newPage,
  controls,
  selectPage,
}) {
  const source = before.bodies[0]
  const instances = Array.from({ length: 1000 }, (_, i) => ({
    id: 'linked-' + i,
    name: 'Linked ' + i,
    instance: {
      sourceId: source.id,
      matrix: [
        [1, 0, 0, (i % 40) * 12],
        [0, 1, 0, Math.floor(i / 40) * 12],
        [0, 0, 1, 0],
        [0, 0, 0, 1],
      ],
    },
  }))
  const scene = { ...before, bodies: [source, ...instances] }
  await menu.click()
  await topbar.locator('input[accept=".json,application/json"]').setInputFiles({
    name: 'large-linked.json',
    mimeType: 'application/json',
    buffer: Buffer.from(JSON.stringify(scene)),
  })
  await closeMenu()
  await ready()
  const loaded = await exportDoc('loaded-1000.json')
  assert.deepEqual(loaded, scene)
  const orbit = await measureOrbit({ page, solid, measureGpu, verifySvg, ready })
  await solid.getByRole('button', { name: source.name, exact: true }).click()
  await page.getByRole('button', { name: 'Команды', exact: true }).click()
  await search.fill('Удалить')
  const row = options.filter({ has: page.getByText('Удалить', { exact: true }) }).first()
  await row.evaluate(node => {
    node.addEventListener(
      'click',
      () => {
        const started = performance.now()
        window.deletionRefusalLatency = new Promise(resolve => {
          const observer = new MutationObserver(() => {
            if (!document.querySelector('.error-bar')?.textContent.includes('1000')) return
            observer.disconnect()
            resolve(performance.now() - started)
          })
          observer.observe(document.body, { subtree: true, childList: true, characterData: true })
        })
      },
      { capture: true, once: true },
    )
  })
  await row.click()
  await page
    .getByText(/Нельзя удалить источник.*1000/)
    .first()
    .waitFor()
  const latencyMs = await page.evaluate(() => window.deletionRefusalLatency)
  assert.ok(Number.isFinite(latencyMs))
  assert.deepEqual(await exportDoc('refused-1000.json'), scene)
  await topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
  await page.reload()
  assert.deepEqual(await exportDoc('reloaded-1000.json'), scene)
  const { chosen, pair, allIds } = await verifyIsolation({ page, solid, scene, instances, verifySvg, exportDoc, ready })
  const keydownToReadyMs = {}
  async function measureEdit(label) {
    await execute(label, 'keyboard', true)
    const elapsed = await page.evaluate(() => performance.now() - window.editKeydownTime)
    assert.ok(Number.isFinite(elapsed) && elapsed > 0)
    keydownToReadyMs[label] = elapsed
  }
  await measureEdit('Сделать независимым')
  await solid.getByRole('button', { name: 'Сделать независимым', exact: true }).waitFor({ state: 'hidden' })
  const detached = await exportDoc('detached-1000.json')
  assert.deepEqual(
    detached.bodies.filter(body => body.id !== chosen.id),
    scene.bodies.filter(body => body.id !== chosen.id),
  )
  const body = detached.bodies.find(body => body.id === chosen.id)
  assert.ok(body && !body.instance)
  assert.deepEqual(body.mesh.indices, source.mesh.indices)
  assert.deepEqual(
    body.mesh.positions,
    source.mesh.positions.map((value, i) => value + chosen.instance.matrix[i % 3][3]),
  )
  await measureEdit('Отменить')
  assert.deepEqual(await exportDoc('undo-detach-1000.json'), scene)
  await measureEdit('Повторить')
  assert.deepEqual(await exportDoc('redo-detach-1000.json'), detached)
  await topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
  const crashRecovery = process.argv.includes('--crash-after-detach')
  if (crashRecovery) {
    const url = page.url()
    const session = await context.newCDPSession(page)
    const crashed = page.waitForEvent('crash')
    void session.send('Page.crash').catch(() => {})
    await crashed
    await page.close()
    page = await newPage()
    topbar = selectPage(page).topbar
    await page.goto(url)
    await topbar.getByRole('status', { name: 'Сохранено в браузере', exact: true }).waitFor()
    assert.deepEqual(await exportDoc('crash-recovered-detach-1000.json'), detached)
  }
  await page.reload()
  assert.deepEqual(await exportDoc('reloaded-detach-1000.json'), detached)
  const concurrentRecovery = await verifyConcurrentRecovery({
    page,
    detached,
    source,
    newPage,
    context,
    controls,
    selectPage,
    exportDoc,
  })
  return {
    concurrentRecovery,
    crashAfterSavedDetachVerified: crashRecovery,
    keydownToReadyMs,
    orbit,
    ...(verifySvg
      ? { svgBodiesBefore: allIds.length, svgIsolatedBody: chosen.id, svgBodiesRestored: allIds.length }
      : {}),
    isolationLevels: [pair, [chosen.id]],
    keyboardExitLevels: 2,
    isolationReloadExact: true,
    isolationExitPreservedDocument: true,
    detachedId: chosen.id,
    remainingLinked: detached.bodies.filter(body => body.instance).length,
    detachedPlacementExact: true,
    detachHistoryExact: true,
    detachedReloadExact: true,
    instances: instances.length,
    refusedSource: source.id,
    clickToErrorDomMs: latencyMs,
    documentExactlyPreserved: true,
    reloadExact: true,
  }
}
