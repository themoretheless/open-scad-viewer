import { createHash, randomUUID } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))
const stampPath = resolve(root, 'crates/target/.osv-build-geometry-stamp-v1.json')

const REQUIRED_OUTPUTS = [
  'src/generated/vr-core/bytes.ts',
  'src/generated/wasm-brotli/bytes.ts',
  'src/generated/geometry-kernels/bytes.ts',
  'src/generated/geometry-kernels/identity.ts',
  'src/generated/geometry-kernels/kernel_bg.wasm',
  'src/generated/language-kernel/bytes.ts',
  'src/generated/language-kernel/identity.ts',
  'src/generated/language-kernel/kernel_bg.wasm',
  'src/generated/photogrammetry/bytes.ts',
  'src/generated/harfbuzz/bytes.ts',
  'public/wasm/geometry-kernel.wasm',
  'public/wasm/language-kernel.wasm',
  'public/wasm/photogrammetry.wasm',
]

function walkInputs(dir, out) {
  if (!existsSync(dir)) return
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === 'target' || entry.name === '.git' || entry.name === 'node_modules') continue
    const full = resolve(dir, entry.name)
    if (entry.isDirectory()) walkInputs(full, out)
    else if (entry.isFile()) {
      const st = statSync(full)
      out.push(`${full.slice(root.length + 1)}:${st.size}:${Math.trunc(st.mtimeMs)}`)
    }
  }
}

function computeInputDigest() {
  const entries = []
  walkInputs(resolve(root, 'crates'), entries)
  for (const rel of [
    'rust-toolchain.toml',
    'package.json',
    'package-lock.json',
    'scripts/build-vr.mjs',
    'scripts/build-wasm-brotli.mjs',
    'scripts/build-geometry-kernels.mjs',
    'scripts/build-language-kernel.mjs',
    'scripts/build-photogrammetry.mjs',
    'scripts/pack-geometry-kernel.mjs',
    'scripts/pack-language-kernel.mjs',
    'scripts/pack-photogrammetry.mjs',
    'scripts/pack-harfbuzz.mjs',
    'scripts/wasm-optimize.mjs',
    'scripts/compact-wasm-tables.mjs',
    'scripts/reproducible-cargo.mjs',
    'scripts/geometry-kernel-cargo.mjs',
  ]) {
    const full = resolve(root, rel)
    if (existsSync(full)) {
      const st = statSync(full)
      entries.push(`${rel}:${st.size}:${Math.trunc(st.mtimeMs)}`)
    }
  }
  entries.sort()
  return createHash('sha256').update(entries.join('\n')).digest('hex')
}

function outputsSnapshot() {
  const out = {}
  for (const rel of REQUIRED_OUTPUTS) {
    const full = resolve(root, rel)
    if (!existsSync(full)) return null
    const st = statSync(full)
    if (!st.isFile() || st.size <= 0) return null
    out[rel] = `${st.size}:${Math.trunc(st.mtimeMs)}`
  }
  return out
}

const force = process.argv.includes('--force') || process.env.OSV_FORCE_GEOMETRY_BUILD === '1'
const inputDigest = computeInputDigest()
const currentOutputs = outputsSnapshot()

if (!force && currentOutputs && existsSync(stampPath)) {
  try {
    const saved = JSON.parse(readFileSync(stampPath, 'utf8'))
    if (
      saved?.inputDigest === inputDigest &&
      saved?.outputs &&
      REQUIRED_OUTPUTS.every(rel => saved.outputs[rel] === currentOutputs[rel])
    ) {
      console.log('build:geometry: Rust/WASM inputs and packaged outputs unchanged (fast stamp hit)')
      process.exit(0)
    }
  } catch {
    /* rebuild on unreadable stamp */
  }
}

for (const script of [
  'scripts/build-vr.mjs',
  'scripts/build-geometry-kernels.mjs',
  'scripts/build-language-kernel.mjs',
  'scripts/build-photogrammetry.mjs',
  'scripts/pack-harfbuzz.mjs',
]) {
  const res = spawnSync(process.execPath, [resolve(root, script)], {
    cwd: root,
    stdio: 'inherit',
    env: { ...process.env, OSV_WASM_BROTLI_BUILT_IN_BATCH: '1' },
  })
  if (res.error) throw res.error
  if (res.status !== 0) process.exit(res.status ?? 1)
}

const publishedOutputs = outputsSnapshot()
if (publishedOutputs) {
  const tmp = `${stampPath}.${process.pid}.${randomUUID()}.tmp`
  try {
    mkdirSync(resolve(root, 'crates/target'), { recursive: true })
    writeFileSync(tmp, JSON.stringify({ inputDigest, outputs: publishedOutputs }, null, 2) + '\n', { flag: 'wx' })
    renameSync(tmp, stampPath)
  } catch {
    rmSync(tmp, { force: true })
  }
}
