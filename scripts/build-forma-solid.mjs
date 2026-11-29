// Package the same Forma action model used by the desktop executable for web workers.
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { optimizeWasm } from './wasm-optimize.mjs'

const root = fileURLToPath(new URL('../', import.meta.url))
const target = join(root, 'forma-studio/target')
const output = join(root, 'src/generated/forma-solid')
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
