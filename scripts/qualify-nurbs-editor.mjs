// Inspect the actual editor and geometry worker. Inputs are versioned Rush
// examples, loaded through the file input with a fresh browser profile.
import { strict as assert } from 'node:assert'
import { readFile, writeFile, mkdir } from 'node:fs/promises'
import { createServer } from 'node:http'
import { basename, resolve, sep } from 'node:path'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'
import { referenceCases, root, digest } from './nurbs-qualification.mjs'

const out = resolve(process.argv[2] || 'crates/target/nurbs-browser')
const ids = process.argv.slice(3).map(Number)
const cases = referenceCases(ids.length ? ids : undefined)
const dist = resolve(root, process.env.OSV_NURBS_DIST || 'dist')
const candidate = process.env.OSV_CAD_CANDIDATE
if (candidate && process.env.OSV_NURBS_DIST) throw Error('Choose the local candidate or a built distribution')
function kernel(name) {
  if (!candidate) return resolve(dist, 'wasm/' + name + '-kernel.wasm')
  if (name === 'geometry') return resolve(root, candidate)
  return resolve(
    root,
    process.env.OSV_LANGUAGE_CANDIDATE || 'crates/target/wasm32-unknown-unknown/release/language-candidate.wasm',
  )
}
await mkdir(out, { recursive: true })
let dev
const server = createServer(async (req, res) => {
  try {
    const path = decodeURIComponent(new URL(req.url, 'http://localhost').pathname)
    if (path === '/favicon.ico' || path === '/__openscada/mcp-editor') return res.writeHead(204).end()
    if (dev) return dev.middlewares(req, res, () => res.writeHead(404).end())
    const file = resolve(dist, '.' + (path === '/' ? '/index.html' : path))
    if (!file.startsWith(dist + sep)) return res.writeHead(403).end()
    const mime = {
      html: 'text/html',
      js: 'text/javascript',
      css: 'text/css',
      wasm: 'application/wasm',
      svg: 'image/svg+xml',
      json: 'application/json',
      woff2: 'font/woff2',
    }
    res.setHeader('Content-Type', mime[file.split('.').at(-1)] || 'application/octet-stream')
    res.end(await readFile(file))
  } catch {
    res.writeHead(404).end()
  }
})
const report = {
  mode: candidate ? 'development' : 'distribution',
  geometry: digest(await readFile(kernel('geometry'))),
  language: digest(await readFile(kernel('language'))),
  rows: [],
}
const { playwright } = await loadQualificationPlaywrightPackage()
const browser = await playwright.chromium.launch({
  headless: true,
  args: ['--enable-unsafe-webgpu', '--use-angle=swiftshader', '--enable-unsafe-swiftshader'],
})
report.browser = browser.version()
let page
try {
  // The candidate plugin is serve-only. Exercise it through the same Vite
  // config as dev:cad-candidate, without changing the shipping kernels.
  if (candidate) {
    dev = await (
      await import('vite')
    ).createServer({
      configFile: resolve(root, 'vite.cad-candidate.config.mjs'),
      server: { middlewareMode: true, host: '127.0.0.1', hmr: false, watch: null },
      logLevel: 'error',
    })
  }
  await new Promise((done, fail) => server.once('error', fail).listen(0, '127.0.0.1', done))
  const context = await browser.newContext({
    viewport: { width: 1480, height: 930 },
    locale: 'ru-RU',
    acceptDownloads: false,
  })
  page = await context.newPage()
  page.setDefaultTimeout(60000)
  const errors = []
  page.on('response', r => {
    if (r.status() >= 400) console.error(r.status(), r.url().slice(0, 180))
  })
  page.on('pageerror', e => errors.push(e.message))
  page.on('console', m => {
    if (m.type() === 'error') console.error('Browser:', m.text().slice(0, 240))
  })
  await page.addInitScript(() => {
    const NativeWorker = window.Worker
    window.nurbsRuns = []
    window.Worker = class extends NativeWorker {
      constructor(...args) {
        super(...args)
        this.addEventListener('message', ({ data: m }) => {
          if (!m?.status) return
          const pending = window.nurbsRuns.findLast(
            x => x.jobId === m.jobId && x.sourceSha256 === m.sourceSha256 && !x.done,
          )
          if (!pending) return
          pending.status = m.status
          if (m.status === 'failed') {
            pending.error = m.error?.message
            pending.done = true
          }
          if (m.status === 'succeeded') {
            const meshes = m.scene?.assets ?? m.meshes ?? []
            Object.assign(pending, {
              done: true,
              quality: m.quality,
              execution: m.execution,
              warnings: m.warnings,
              entities: m.scene?.entities?.length ?? meshes.length,
              triangles: meshes.reduce((n, a) => n + a.indices.length / 3, 0),
              area: m.surfaceArea,
              vertices: meshes.reduce((n, a) => n + a.vertices.length / 6, 0),
              reduced: m.reduced,
            })
          }
        })
      }
      postMessage(m, ...args) {
        if (m?.type === 'build')
          window.nurbsRuns.push({ sourceSha256: m.sourceSha256, jobId: m.jobId, quality: m.quality })
        return super.postMessage(m, ...args)
      }
    }
  })
  await page.goto('http://127.0.0.1:' + server.address().port)
  for (const name of ['geometry', 'language']) {
    const response = await context.request.get(new URL('/wasm/' + name + '-kernel.wasm', page.url()).href)
    assert.equal(response.status(), 200)
    assert.equal(digest(await response.body()), report[name])
  }
  const button = name => page.getByRole('button', { name, exact: true })
  await button('Исходный код').click()
  await page.getByRole('checkbox', { name: 'Авто', exact: true }).uncheck()
  const input = page.locator('input[accept=".scad,.r,.mg,text/plain"]')
  const canvas = page.locator('canvas.gpu-canvas')
  const dock = page.locator('#cad-sidebar')
  await dock.waitFor({ state: 'visible' })
  const waitForDraw = () =>
    page.evaluate(
      () =>
        new Promise(resolve => {
          let n = 0
          const tick = () => {
            if (++n === 12) resolve()
            else requestAnimationFrame(tick)
          }
          requestAnimationFrame(tick)
        }),
    )
  async function viewport() {
    await waitForDraw()
    await canvas.waitFor({ state: 'visible' })
    const box = await canvas.boundingBox()
    const side = (await dock.isVisible()) ? await dock.boundingBox() : null
    const panel = await page.locator('.canvas-panel').boundingBox()
    assert(box && panel && box.width > 300 && box.height > 300)
    assert(
      Math.abs(box.x + box.width - (side?.x ?? panel.x + panel.width)) <= 1,
      'Viewport must end at the visible edge',
    )
    return box
  }
  const open = await viewport()
  await button('Боковая панель').click()
  await dock.waitFor({ state: 'hidden' })
  const wide = await viewport()
  assert(wide.width > open.width + 100)
  await button('Боковая панель').click()
  await dock.waitFor({ state: 'visible' })
  report.viewport = { openWidth: open.width, closedWidth: wide.width, height: open.height }
  for (const { id, key, file, source, sha256 } of cases) {
    const start = await page.evaluate(() => window.nurbsRuns.length)
    await input.setInputFiles({ name: basename(file), mimeType: 'text/plain', buffer: Buffer.from(source) })
    await button('Собрать').click()
    const job = await page
      .waitForFunction(
        ({ start, sha256 }) =>
          window.nurbsRuns
            .slice(start)
            .find(x => x.sourceSha256 === sha256 && x.done && (x.status === 'failed' || !x.reduced)),
        { start, sha256 },
        { timeout: 150000 },
      )
      .then(h => h.jsonValue())
    console.log(key, job.status, job.triangles, job.warnings)
    assert.equal(job.status, 'succeeded', job.error)
    assert(job.triangles > 0 && job.vertices >= 3 && job.entities > 0)
    assert.deepEqual(errors, [])
    await button('Вписать').click()
    assert.equal(job.quality, 'full')
    assert.equal(job.execution.automaticFallback, false)
    assert.equal(job.execution.kernelFingerprint, 'sha256:' + report.geometry)
    assert(job.area > 0 && Number.isFinite(job.area))
    assert(
      job.warnings.every(m => m === 'Open surface: enclosed volume is undefined.'),
      JSON.stringify(job.warnings),
    )
    await viewport()
    const shot = await canvas.screenshot({ path: resolve(out, key + '.png'), animations: 'disabled' })
    report.rows.push({ id, key, file, sha256, ...job, screenshot: digest(shot) })
    if (key === cases[0].key) {
      await button('Боковая панель').click()
      await button('Вписать').click()
      await viewport()
      await canvas.screenshot({ path: resolve(out, 'wide.png') })
      await button('Боковая панель').click()
    }
    await writeFile(resolve(out, 'editor.json'), JSON.stringify(report, null, 2) + '\n')
  }
  await contactSheets(context)
} catch (e) {
  if (page) {
    console.error(
      'Last requests:',
      JSON.stringify(await page.evaluate(() => window.nurbsRuns?.slice(-3)).catch(() => [])).slice(0, 930),
    )
    await page.screenshot({ path: resolve(out, 'error.png') }).catch(() => {})
  }
  throw e
} finally {
  await browser.close()
  server.close()
  await dev?.close()
}

async function contactSheets(context) {
  const sheet = await context.newPage()

  for (let i = 0; i < report.rows.length; i += 12) {
    const images = []
    for (const { key, file } of report.rows.slice(i, i + 12)) {
      const picture = await readFile(resolve(out, key + '.png'))
      images.push(
        '<figure><img src="data:image/png;base64,' +
          picture.toString('base64') +
          '"><figcaption>' +
          key +
          ' · ' +
          basename(file) +
          '</figcaption></figure>',
      )
    }
    await sheet.setViewportSize({ width: 1280, height: Math.ceil(images.length / 4) * 406 + 8 })
    await sheet.setContent(
      '<style>body{display:grid;grid-template-columns:repeat(4,1fr);background:#e7e9ed;gap:8px;margin:8px}figure{margin:0;background:white}img{width:100%;height:358px;object-fit:contain}figcaption{font:13px system-ui;padding:6px 4px 9px;text-align:center;color:#182535}</style>' +
        images.join(''),
    )
    await sheet.screenshot({ path: resolve(out, 'review-' + (i / 12 + 1) + '.jpg'), quality: 92, fullPage: true })
  }
  await sheet.close()
}
