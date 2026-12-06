import { spawnSync } from 'node:child_process'
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, isAbsolute, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { isMainThread, parentPort, Worker, workerData } from 'node:worker_threads'
import { cachedWasmOptimization } from './wasm-opt-cache.mjs'

// Binaryen's size pass after cargo: measured -11% on the geometry kernel, which also keeps it under
// the 8 MB ceiling browsers place on main-thread instantiation. Required, so every build of a
// fingerprinted artifact produces the same bytes on every machine.
const wasmOpt = fileURLToPath(new URL('../node_modules/binaryen/bin/wasm-opt', import.meta.url))

export function optimizeWasm(
  file,
  {
    nativePath = process.env.OSV_WASM_OPT_NATIVE,
    input = readFileSync(file),
    mergeSimilar = false,
    foldCode = false,
    stack = false,
    hoistConstantsOnly = false,
  } = {},
) {
  if (!existsSync(wasmOpt)) throw new Error('wasm-opt (binaryen) is required to build the kernels: run `npm ci`.')
  const driver = optimizerDriver(nativePath)
  const flags = [
    ...(foldCode ? ['--code-folding'] : []),
    ...(mergeSimilar ? ['--merge-similar-functions'] : []),
    ...(hoistConstantsOnly ? ['--const-hoisting', '--reorder-globals'] : ['-Oz']),
    ...(foldCode ? ['--reorder-functions', '--reorder-globals'] : []),
    '--enable-bulk-memory',
    '--enable-sign-ext',
    '--enable-nontrapping-float-to-int',
    '--enable-mutable-globals',
    '--enable-reference-types',
    '--enable-multivalue',
    ...(stack ? ['--generate-stack-ir', '--optimize-stack-ir'] : []),
  ]
  return cachedWasmOptimization({
    input,
    tool: readFileSync(driver.path),
    flags,
    cacheDir: join(dirname(file), '.osv-wasm-opt-cache'),
    optimize: () => optimizeSnapshot(input, flags, driver),
  })
}

export function optimizeWasmAsync(file, options = {}) {
  const payload = {
    file,
    options: {
      ...options,
      input: options.input ? Uint8Array.prototype.slice.call(options.input) : undefined,
    },
  }
  return new Promise((resolvePromise, rejectPromise) => {
    const worker = new Worker(new URL(import.meta.url), { workerData: payload })
    let settled = false
    worker.once('message', msg => {
      settled = true
      if (msg?.ok) resolvePromise(Buffer.from(msg.bytes))
      else rejectPromise(new Error(msg?.message ?? 'wasm-opt worker failed'))
    })
    worker.once('error', err => {
      if (!settled) {
        settled = true
        rejectPromise(err)
      }
    })
    worker.once('exit', code => {
      if (!settled) {
        settled = true
        rejectPromise(new Error(`wasm-opt worker exited with code ${code}`))
      }
    })
  })
}

function detectSystemNativeWasmOpt(expectedMajor) {
  if (process.env.OSV_DISABLE_AUTO_NATIVE_WASM_OPT === '1') return null
  const probe = spawnSync(process.platform === 'win32' ? 'where' : 'which', ['wasm-opt'], { encoding: 'utf8' })
  if (probe.error || probe.status !== 0) return null
  const candidate = probe.stdout
    .split(/\r?\n/u)
    .map(s => s.trim())
    .find(Boolean)
  if (!candidate || !isAbsolute(candidate) || !existsSync(candidate)) return null
  const version = spawnSync(candidate, ['--version'], { encoding: 'utf8' })
  const actual = /wasm-opt version (\d+)\b/.exec(version.stdout ?? '')?.[1]
  return version.status === 0 && actual === expectedMajor ? candidate : null
}

function optimizerDriver(nativePath) {
  const expected = JSON.parse(
    readFileSync(fileURLToPath(new URL('../node_modules/binaryen/package.json', import.meta.url)), 'utf8'),
  ).version.split('.')[0]
  if (nativePath === '') return { path: wasmOpt, executable: process.execPath, prefix: [wasmOpt] }
  const selected = nativePath ?? detectSystemNativeWasmOpt(expected)
  if (!selected) return { path: wasmOpt, executable: process.execPath, prefix: [wasmOpt] }
  if (!isAbsolute(selected) || !existsSync(selected))
    throw new Error('OSV_WASM_OPT_NATIVE must name an existing absolute executable path')
  const version = spawnSync(selected, ['--version'], { encoding: 'utf8' })
  if (version.error) throw version.error
  const actual = /wasm-opt version (\d+)\b/.exec(version.stdout)?.[1]
  if (version.status !== 0 || actual !== expected)
    throw new Error(`Native wasm-opt version must match Binaryen ${expected}; received ${actual ?? 'unknown'}`)
  return { path: selected, executable: selected, prefix: [] }
}

function optimizeSnapshot(input, flags, driver) {
  const before = input.length
  // Cargo owns the input. Re-optimizing its cached output changes the build
  // recipe on every invocation, so publish bytes from a separate scratch file.
  const temporary = mkdtempSync(join(tmpdir(), 'osv-wasm-opt-'))
  const output = join(temporary, 'optimized.wasm')
  try {
    const snapshot = join(temporary, 'input.wasm')
    writeFileSync(snapshot, input)
    const result = spawnSync(driver.executable, [...driver.prefix, ...flags, snapshot, '-o', output], {
      stdio: 'inherit',
    })
    if (result.error) throw result.error
    if (result.status !== 0) throw new Error(`wasm-opt failed (${result.signal ?? result.status})`)
    const bytes = readFileSync(output)
    const after = bytes.length
    console.log(`wasm-opt: ${before} -> ${after} bytes (${((1 - after / before) * 100).toFixed(1)}% smaller)`)
    return bytes
  } finally {
    rmSync(temporary, { recursive: true, force: true })
  }
}

if (!isMainThread && workerData?.file) {
  try {
    const bytes = optimizeWasm(workerData.file, workerData.options)
    parentPort?.postMessage({ ok: true, bytes })
  } catch (err) {
    parentPort?.postMessage({ ok: false, message: err instanceof Error ? err.message : String(err) })
  }
}
