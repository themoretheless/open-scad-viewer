// Package the same Forma action model used by the desktop executable for web workers.
import { execFileSync } from 'node:child_process'
import { createHash, randomUUID } from 'node:crypto'
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync,
} from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { optimizeWasm } from './wasm-optimize.mjs'

const root = fileURLToPath(new URL('../', import.meta.url))
const target = join(root, 'forma-studio/target')
const output = join(root, 'src/generated/forma-solid')
const fastStampPath = join(target, '.osv-forma-solid-stamp-v1.json')

const REQUIRED_OUTPUTS = ['src/generated/forma-solid/solid.js', 'src/generated/forma-solid/solid_bg.wasm']

function walkInputs(dir, entries) {
  if (!existsSync(dir)) return
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    if (entry.name === 'target' || entry.name === '.git' || entry.name === 'node_modules') continue
    const full = resolve(dir, entry.name)
    if (entry.isDirectory()) walkInputs(full, entries)
    else if (entry.isFile()) {
      const st = statSync(full)
      entries.push(`${full.slice(root.length + 1)}:${st.size}:${Math.trunc(st.mtimeMs)}`)
    }
  }
}

function computeInputDigest() {
  const entries = []
  walkInputs(join(root, 'forma-studio'), entries)
  for (const dep of [
    'crates/nurbs-core',
    'crates/nurbs-numerics',
    'crates/nurbs-geometry',
    'crates/value-codec',
    'crates/geometry-ops',
    'crates/mesh-topology',
    'crates/planar-geometry',
    'crates/polygon-core',
    'crates/mechanical-core',
  ]) {
    walkInputs(join(root, dep), entries)
  }
  for (const rel of ['rust-toolchain.toml', 'scripts/build-forma-solid.mjs', 'scripts/wasm-optimize.mjs']) {
    const full = join(root, rel)
    if (existsSync(full)) {
      const st = statSync(full)
      entries.push(`${rel}:${st.size}:${Math.trunc(st.mtimeMs)}`)
    }
  }
  entries.sort()
  return createHash('sha256').update(entries.join('\n')).digest('hex')
}

function outputsSnapshot() {
  const snap = {}
  for (const rel of REQUIRED_OUTPUTS) {
    const full = join(root, rel)
    if (!existsSync(full)) return null
    const st = statSync(full)
    if (!st.isFile() || st.size <= 0) return null
    snap[rel] = `${st.size}:${Math.trunc(st.mtimeMs)}`
  }
  return snap
}

const inputDigest = computeInputDigest()
const currentOutputs = outputsSnapshot()
if (process.env.OSV_FORCE_FORMA_SOLID_BUILD !== '1' && currentOutputs && existsSync(fastStampPath)) {
  try {
    const saved = JSON.parse(readFileSync(fastStampPath, 'utf8'))
    if (
      saved?.inputDigest === inputDigest &&
      saved?.outputs &&
      REQUIRED_OUTPUTS.every(rel => saved.outputs[rel] === currentOutputs[rel])
    ) {
      process.exit(0)
    }
  } catch {
    /* rebuild on unreadable stamp */
  }
}

execFileSync(
  'cargo',
  [
    'build',
    '--locked',
    '--lib',
    '--manifest-path',
    'forma-studio/Cargo.toml',
    '--no-default-features',
    '--profile',
    'web',
    '--target',
    'wasm32-unknown-unknown',
    '--target-dir',
    target,
  ],
  { cwd: root, stdio: 'inherit' },
)
const binary = join(target, 'wasm32-unknown-unknown/web/openscad_forma_studio.wasm')
const version = execFileSync('wasm-bindgen', ['--version'])
const digest = createHash('sha256').update(readFileSync(binary)).update(version).update('wasm-opt-v1').digest('hex')
mkdirSync(output, { recursive: true })
let current
try {
  current = readFileSync(join(output, 'stamp'), 'utf8') === digest
  if (current) {
    for (const name of ['solid.js', 'solid_bg.wasm']) {
      if (!statSync(join(output, name)).size) current = false
    }
  }
} catch {
  current = false
}
if (!current) {
  const staging = mkdtempSync(join(output, '.pack-'))
  try {
    execFileSync(
      'wasm-bindgen',
      ['--target', 'web', '--no-typescript', '--out-dir', staging, '--out-name', 'solid', binary],
      { stdio: 'inherit' },
    )
    const stagedWasm = join(staging, 'solid_bg.wasm')
    const wasmOpt = fileURLToPath(new URL('../node_modules/binaryen/bin/wasm-opt', import.meta.url))
    execFileSync(
      process.execPath,
      [
        wasmOpt,
        '--strip-debug',
        '--strip-dwarf',
        '--strip-producers',
        '--enable-bulk-memory',
        '--enable-sign-ext',
        '--enable-nontrapping-float-to-int',
        '--enable-mutable-globals',
        '--enable-reference-types',
        '--enable-multivalue',
        stagedWasm,
        '-o',
        stagedWasm,
      ],
      { stdio: 'inherit' },
    )
    writeFileSync(stagedWasm, optimizeWasm(stagedWasm))
    for (const name of ['solid_bg.wasm', 'solid.js']) renameSync(join(staging, name), join(output, name))
    writeFileSync(join(output, 'stamp'), digest)
  } finally {
    rmSync(staging, { recursive: true, force: true })
  }
}

const publishedOutputs = outputsSnapshot()
if (publishedOutputs) {
  const tmp = `${fastStampPath}.${process.pid}.${randomUUID()}.tmp`
  try {
    mkdirSync(target, { recursive: true })
    writeFileSync(tmp, JSON.stringify({ inputDigest, outputs: publishedOutputs }, null, 2) + '\n', { flag: 'wx' })
    renameSync(tmp, fastStampPath)
  } catch {
    rmSync(tmp, { force: true })
  }
}
