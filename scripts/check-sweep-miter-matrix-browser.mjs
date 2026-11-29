import { checkSolidPublication } from './sweep-browser-solid-publication.mjs'
import { checkSweepCancellation } from './sweep-browser-cancellation.mjs'
import { checkSweepViewport } from './sweep-browser-viewport.mjs'
import { selectSweepMiterSources } from './sweep-miter-sources.mjs'
import { installSweepWorkerProbe } from './sweep-browser-worker-probe.mjs'
import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { createServer } from 'node:http'
import { mkdir, readFile, readdir, writeFile } from 'node:fs/promises'
import path from 'node:path'
import { loadQualificationPlaywrightPackage } from './qualificationPlaywrightPackage.mjs'

const dist = path.resolve(
  process.argv.find(a => a.startsWith('--dist-directory='))?.slice('--dist-directory='.length) ?? 'dist',
)
const output = path.resolve(process.argv[2] ?? 'docs/qualification/sweep-ui-matrix-2026-10-03')
const filter = process.argv.find(a => a.startsWith('--mode='))?.slice(7)
const widthFilter = Number(process.argv.find(a => a.startsWith('--width='))?.slice(8))
const startAt = process.argv.find(a => a.startsWith('--start-at='))?.slice('--start-at='.length)
const nativeRunningCancel = process.argv.includes('--native-running-cancel')
const nativeCancel = process.argv.includes('--native-cancel') || nativeRunningCancel
const surfaceMode = process.argv.includes('--surface')
const bodyBoundaryMode = process.argv.includes('--body-boundary')
const sourceDirectory = path.resolve(
  process.argv.find(a => a.startsWith('--source-directory='))?.slice('--source-directory='.length) ?? 'examples/rush',
)
const lawMatrixMode = process.argv.includes('--law-matrix')
assert.ok(!lawMatrixMode || (!surfaceMode && !bodyBoundaryMode), 'Law matrix requires miter mode')
assert.ok(!(surfaceMode && bodyBoundaryMode), 'Select one UI matrix mode')
// Visible windows require an explicit invocation; inherited environment must
// never turn a background qualification run into a focus-stealing browser.
const headed = process.argv.includes('--headed')
const gpuBackend =
  process.argv.find(a => a.startsWith('--gpu-backend='))?.slice('--gpu-backend='.length) ??
  (process.platform === 'darwin' ? 'metal' : 'auto')
assert.ok(['auto', 'metal', 'swiftshader'].includes(gpuBackend), 'Unknown requested GPU backend')
const evidenceOnly = process.argv.includes('--evidence-only')
assert.ok(!evidenceOnly || (surfaceMode && !headed), 'Evidence-only requires a headless surface run')
const sources = await selectSweepMiterSources({ bodyBoundaryMode, surfaceMode, lawMatrixMode, sourceDirectory, filter })
const viewports = [
  { width: 1440, height: 1000 },
  { width: 600, height: 1000 },
].filter(v => !widthFilter || v.width === widthFilter)
assert.ok(viewports.length, 'Unknown viewport filter')
const caseKey = (viewport, file) => `${viewport.width}:${file}`
const fullInventory = viewports.flatMap(viewport => sources.map(file => caseKey(viewport, file)))
const startIndex = startAt === undefined ? 0 : fullInventory.indexOf(startAt)
assert.ok(startIndex >= 0, 'Unknown start-at case; use WIDTH:SOURCE.r from the selected inventory')
const plannedCaseKeys = fullInventory.slice(startIndex)
const plannedCaseSet = new Set(plannedCaseKeys)
await mkdir(output, { recursive: true })
const sha = bytes => createHash('sha256').update(bytes).digest('hex')
const wasm = await readFile('public/wasm/geometry-kernel.wasm')
const wasmSha = sha(wasm)
assert.equal(
  sha(await readFile('src/generated/geometry-kernels/kernel_bg.wasm')),
  wasmSha,
  'Public and source WASM must match',
)
assert.equal(
  sha(await readFile(path.join(dist, 'wasm/geometry-kernel.wasm'))),
  wasmSha,
  'Rebuild dist after packaging the latest WASM',
)
assert.ok(
  (await readFile('src/generated/geometry-kernels/identity.ts', 'utf8')).includes(wasmSha),
  'Generated identity must match public WASM',
)
const workerFiles = (await readdir(path.join(dist, 'assets'))).filter(name => /^geometry\.worker-.*\.js$/.test(name))
assert.ok(workerFiles.length, 'Built geometry worker asset must exist')
async function workerHasFingerprint(file, visited = new Set()) {
  if (visited.has(file)) return false
  visited.add(file)
  const source = await readFile(path.join(dist, 'assets', file), 'utf8')
  if (source.includes(wasmSha)) return true
  for (const match of source.matchAll(/(?:from|import)["']\.\/([\w.-]+\.js)["']/g)) {
    if (await workerHasFingerprint(match[1], visited)) return true
  }
  return false
}
for (const file of workerFiles)
  assert.ok(await workerHasFingerprint(file), 'Geometry worker and dependencies must use the current WASM fingerprint')
const report = {
  schema: 'sweep-miter-ui-matrix/1',
  recordedAt: new Date().toISOString(),
  scope:
    (bodyBoundaryMode
      ? 'Finite constructor-owned progressive body boundary UI scenarios; '
      : surfaceMode
        ? 'Finite progressive surface UI scenarios; '
        : 'Finite retained-miter UI scenarios; ') +
    ' held dispatch tests lifecycle cancellation, not mid-kernel interruption latency. Headless CPU fallback is not GPU qualification.',
  nativeCancelProbe: nativeCancel,
  nativeRunningCancelProbe: nativeRunningCancel,
  geometryWasmSha256: wasmSha,
  artifactProvenance: {
    sha256: wasmSha,
    byteLength: wasm.length,
    sourcePublicDistVerified: true,
    geometryWorkerFiles: workerFiles,
  },
  appSourceSha256: sha(await readFile('src/App.svt')),
  distIndexSha256: sha(await readFile(path.join(dist, 'index.html'))),
  cases: [],
}
if (nativeRunningCancel)
  report.scope +=
    ' Running probes require authenticated native CPU samples at the profile tail without Debugger suspension, then actual Worker destruction. Measured UI cancellation includes scheduling and is not cooperative kernel polling latency.'
else if (nativeCancel)
  report.scope +=
    ' Native probes pause actual geometry abi_request activations and verify Worker destruction; they do not measure unconstrained cancellation latency.'
report.evidenceOnly = evidenceOnly
report.gpuBackendRequested = gpuBackend
report.selection = { startAt: startAt ?? null, fullInventory, plannedCaseKeys }
if (evidenceOnly) report.scope += ' Evidence-only run excludes viewport rendering qualification.'
report.sourceHashes = Object.fromEntries(
  await Promise.all(
    [
      'src/App.svt',
      'src/kernel/sweepRetainedCorrespondence.ts',
      'src/kernel/geometry/brep.ts',
      'src/kernel/nurbsMiterOwnedBoundary.ts',
      'crates/brep-core/src/sweep_offset/sweep_miter_owned.rs',
      'crates/geometry-bridge/src/cad_miter_owned.rs',
      'crates/nurbs-core/src/sweeps/progressive_sweep/mod.rs',
      'crates/nurbs-core/src/sweeps/progressive_sweep/authored_error.rs',
      'crates/nurbs-core/src/sweeps/progressive_sweep/authored_error/spatial_parameter.rs',
      'crates/nurbs-core/src/sweeps/progressive_sweep/rmf_transport.rs',
      'src/kernel/nurbsSectionProjection.ts',
      'src/kernel/nurbsCircleSectionRepair.ts',
      'src/kernel/miterBodyLayout.ts',
      'src/kernel/sweepBoundaryCertificate.ts',
      'src/features/DirectModeler.svt',
      'src/generated/geometry-kernels/bytes.ts',
      'scripts/check-sweep-miter-matrix-browser.mjs',
      'scripts/sweep-native-cancel-probe.mjs',
    ].map(async file => [file, sha(await readFile(file))]),
  ),
)
const save = () => writeFile(path.join(output, 'matrix.json'), JSON.stringify(report, null, 2) + '\n')
const server = createServer(async (req, res) => {
  try {
    const url = new URL(req.url, 'http://localhost')
    if (url.pathname === '/favicon.ico' || url.pathname === '/__openscada/mcp-editor') {
      res.writeHead(204).end()
      return
    }
    const file = path.resolve(dist, '.' + (url.pathname === '/' ? '/index.html' : decodeURIComponent(url.pathname)))
    if (!file.startsWith(dist + path.sep)) {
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
const { playwright } = await loadQualificationPlaywrightPackage()
const gpuArgs =
  gpuBackend === 'metal'
    ? ['--use-angle=metal', '--enable-features=WebGPU']
    : gpuBackend === 'swiftshader'
      ? ['--use-webgpu-adapter=swiftshader']
      : []
const browser = await playwright.chromium.launch({ headless: !headed, args: ['--enable-unsafe-webgpu', ...gpuArgs] })
report.browser = browser.version()
report.headed = headed
try {
  for (const viewport of viewports)
    for (const file of sources) {
      if (!plannedCaseSet.has(caseKey(viewport, file))) continue
      const source = await readFile(path.join(sourceDirectory, file), 'utf8')
      const name = viewport.width + '-' + file.replace(/\.r$/, '')
      const directory = path.join(output, name)
      await mkdir(directory, { recursive: true })
      const context = await browser.newContext({ viewport, acceptDownloads: true })
      const page = await context.newPage(),
        pageErrors = []
      page.setDefaultTimeout(30000)
      page.on('pageerror', error => pageErrors.push(error.message))
      page.on('console', message => {
        if (message.type() === 'error') pageErrors.push(message.text() + ' ' + message.location().url)
      })
      const entry = { viewport, file, sourceSha256: sha(source), assertions: [], pageErrors, status: 'running' }
      report.cases.push(entry)
      await save()
      try {
        await page.addInitScript(installSweepWorkerProbe)
        await page.goto(`http://127.0.0.1:${server.address().port}`)
        entry.gpuAdapter = await page.evaluate(async () => {
          const adapter = await navigator.gpu?.requestAdapter()
          return adapter
            ? {
                vendor: adapter.info.vendor,
                architecture: adapter.info.architecture,
                device: adapter.info.device,
                description: adapter.info.description,
              }
            : null
        })
        if (gpuBackend !== 'auto')
          assert.ok(entry.gpuAdapter, 'Requested backend must provide an actual WebGPU adapter')
        const sourceButton = page.getByRole('button', { name: 'Исходный код', exact: true })
        const openSource = async () => {
          if ((await sourceButton.getAttribute('aria-pressed')) !== 'true') await sourceButton.click()
        }
        await openSource()
        await page.getByRole('checkbox', { name: 'Авто', exact: true }).uncheck()
        const fillSource = async text => {
          await openSource()
          const editor = page.locator('textarea.code-input:visible, .code-editor-cm .cm-content:visible')
          if (await editor.evaluate(element => element instanceof HTMLTextAreaElement)) {
            await editor.fill(text)
            return
          }
          await editor.press('ControlOrMeta+a')
          await page.keyboard.insertText(text)
        }
        const load = async text =>
          page
            .locator('input[type="file"][accept*=".scad"][accept*=".r"]')
            .setInputFiles({ name: 'sweep-matrix.r', mimeType: 'text/plain', buffer: Buffer.from(text) })
        const build = async () => {
          await page.getByRole('button', { name: 'Собрать', exact: true }).click()
          await page.waitForFunction(
            () => {
              const b = [...document.querySelectorAll('.editor-toolbar button')].find(
                b => b.textContent.trim() === 'Собрать',
              )
              return b && !b.disabled
            },
            {},
            { timeout: 120000 },
          )
        }
        const assertBuilt = async () => {
          assert.equal(
            await page.locator('.message.error').count(),
            0,
            `${file}: ${(await page.locator('.message.error').allTextContents()).join(' ')}`,
          )
          assert.match(await page.locator('.stats').innerText(), /Треугольники|треугольник|Triangles/)
        }
        const toSolid = async () => {
          const button = page.getByRole('button', { name: 'В Solid', exact: true })
          if (!(await button.isVisible())) await page.locator('.editor-toolbar .more-menu > summary').click()
          await button.click()
        }
        const solid = page.getByRole('region', { name: 'Solid — CAD-лепка', exact: true })
        const download = async label => {
          const sourceWasOpen = (await sourceButton.getAttribute('aria-pressed')) === 'true'
          if (sourceWasOpen) await sourceButton.click()
          const topbar = page.locator('#solid-topbar-slot')
          const menu = topbar.locator('summary[title="Файл"]')
          if (await menu.evaluate(e => !e.parentElement.open)) await menu.click()
          const pending = page.waitForEvent('download')
          await topbar.getByRole('button', { name: 'Скачать проект JSON', exact: true }).click()
          const item = await pending
          assert.equal(await item.failure(), null)
          const file = path.join(directory, label + '.json')
          await item.saveAs(file)
          if (await menu.evaluate(e => e.parentElement.open)) await menu.click()
          const document = JSON.parse(await readFile(file, 'utf8'))
          if (sourceWasOpen) await openSource()
          return document
        }
        const waitSolidFinished = () =>
          page.waitForFunction(
            () => ![...document.querySelectorAll('.editor-toolbar button')].some(b => b.textContent.trim() === '…'),
            {},
            { timeout: 120000 },
          )
        await load(source)
        await build()
        await assertBuilt()
        entry.assertions.push({ case: 'build', status: 'passed' })
        await checkSweepViewport({
          gpuBackend,
          surfaceMode,
          page,
          entry,
          bodyBoundaryMode,
          source,
          load,
          build,
          assertBuilt,
          evidenceOnly,
          file,
          viewport,
        })
        const persistenceError = page.locator('.persistence-error')
        entry.previewWorkspacePersistence = {
          error: (await persistenceError.count()) ? await persistenceError.getAttribute('title') : null,
        }
        await save()
        await page.screenshot({ path: path.join(directory, 'preview.png'), fullPage: true })
        await checkSweepCancellation({
          nativeCancel,
          surfaceMode,
          browser,
          wasm,
          bodyBoundaryMode,
          file,
          source,
          fillSource,
          nativeRunningCancel,
          page,
          entry,
          sha,
          load,
          build,
          assertBuilt,
          toSolid,
          waitSolidFinished,
          download,
        })
        await load(source)
        await toSolid()
        if (surfaceMode) {
          await waitSolidFinished()
          const error = page.locator('.message.error')
          await error.waitFor()
          assert.match(await error.innerText(), /Solid source requires native B-rep bodies/i)
          assert.equal((await download('unproved-solid-refused')).bodies.length, 0)
          entry.assertions.push({
            case: surfaceMode
              ? 'surface-solid-refusal'
              : bodyBoundaryMode
                ? 'bounded-closed-body-solid-refusal'
                : 'unproved-spatial-solid-refusal',
            status: 'passed',
          })
          await page
            .locator('#solid-topbar-slot')
            .getByRole('status', { name: 'Сохранено в браузере', exact: true, includeHidden: true })
            .waitFor({ state: 'attached' })
          await page.reload()
          await solid.waitFor()
          await solid
            .getByRole('status', { name: 'history-restore', exact: true })
            .waitFor({ state: 'hidden', timeout: 120000 })
          assert.equal((await download('refused-restored')).bodies.length, 0)
          entry.assertions.push({ case: 'refused-empty-project-restoration', status: 'passed' })
          await openSource()
          await page.getByRole('checkbox', { name: 'Авто', exact: true }).uncheck()

          const invalid = surfaceMode
            ? source
                .replace(
                  /^(path\s*=\s*bezier_curve\(points:\s*)\[\[([^\]]+)\],\[[^\]]+\]/m,
                  (_, prefix, first) => `${prefix}[[${first}],[${first}]`,
                )
                .replace(
                  /^(path\s*=\s*line_curve\(start:\s*)(\[[^\]]+\])(\s*,end:\s*)\[[^\]]+\]/m,
                  (_, prefix, first, separator) => `${prefix}${first}${separator}${first}`,
                )
                .replace(/^(path\s*=\s*circle_curve\([^\n]*radius:\s*)[^)]+/m, (_, prefix) => `${prefix}0mm`)
                .replace(
                  /^path\s*=\s*nurbs_curve\([\s\S]*?\)\s*\n/m,
                  'path = bezier_curve(points: [[0,0,0],[0,0,0]])\n',
                )
            : bodyBoundaryMode
              ? source.replace(/^(path\s*=\s*circle_curve\([^\n]*radius:\s*)[^)]+/m, (_, prefix) => `${prefix}0mm`)
              : source.replace(/\bpoints: \[\[([^\]]+)\],\[[^\]]+\]/, (_, first) => `points: [[${first}],[${first}]`)
          assert.notEqual(invalid, source)
          await load(invalid)
          await build()
          await page.locator('.message.error').waitFor()
          entry.assertions.push({ case: 'invalid-path-build-refusal', status: 'passed' })
          await toSolid()
          await waitSolidFinished()
          await page.locator('.message.error').waitFor()
          assert.equal((await download('invalid-refused')).bodies.length, 0)
          entry.assertions.push({ case: 'invalid-path-solid-refusal', status: 'passed', emptyProjectPreserved: true })
          assert.deepEqual(pageErrors, [])
          entry.status = 'passed'
          console.log(viewport.width, file, entry.assertions.length, 'checks passed (Solid refused)')
          continue
        }
        await checkSolidPublication({
          waitSolidFinished,
          page,
          file,
          solid,
          download,
          entry,
          sha,
          gpuBackend,
          directory,
          openSource,
          source,
          load,
          build,
          toSolid,
          bodyBoundaryMode,
        })
        assert.deepEqual(pageErrors, [])
        entry.status = 'passed'
        console.log(viewport.width, file, entry.assertions.length, 'checks passed')
      } catch (error) {
        entry.status = 'failed'
        entry.error = error.message
        // Preserve the primary failure before fallible diagnostic UI operations.
        await save()
        try {
          entry.bodyText = (await page.locator('body').innerText()).slice(-10000)
        } catch (diagnostic) {
          entry.bodyTextError = diagnostic.message
        }
        try {
          await page.screenshot({ path: path.join(directory, 'failure.png'), fullPage: true })
        } catch (diagnostic) {
          entry.failureScreenshotError = diagnostic.message
        }
        throw error
      } finally {
        await save()
        await context.close()
      }
    }
  assert.deepEqual(
    report.cases.map(c => caseKey(c.viewport, c.file)),
    plannedCaseKeys,
    'Every selected case must run exactly once',
  )
  assert.ok(report.cases.every(c => c.status === 'passed'))
  report.passed = true
  await save()
} finally {
  await browser.close()
  await new Promise(resolve => server.close(resolve))
}
