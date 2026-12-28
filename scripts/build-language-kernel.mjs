import { spawnSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'
import { packLanguageKernel } from './pack-language-kernel.mjs'
import { optimizeWasm } from './wasm-optimize.mjs'
import { reproducibleCargo } from './reproducible-cargo.mjs'
// The OpenSCAD and RushGraph frontends ship separately from the geometry kernel: a session that never
// builds source never downloads them, and the geometry module stays under the browsers' main-thread
// instantiation ceiling. Same transport and symbol policy as build-geometry-kernels.mjs.
const root = fileURLToPath(new URL('../', import.meta.url)),
  output = resolve(root, 'src/generated/language-kernel')
const publicWasm = resolve(root, 'public/wasm')
const cargoTarget = resolve(root, 'crates/target')
const reproducible = reproducibleCargo(root)
// Keep native profiles intact; only the browser language module uses size-first codegen.
const languageSizeFlags = ['languages-bridge', 'rush-frontend', 'rush-runtime', 'openscad-core'].flatMap(name => [
  '--config',
  `profile.release.package.${name}.opt-level="z"`,
])
const result = spawnSync(
  'cargo',
  [
    'build',
    '--locked',
    '--release',
    '--config',
    'profile.release.strip="symbols"',
    ...languageSizeFlags,
    ...reproducible.args,
    '--target',
    'wasm32-unknown-unknown',
    '--manifest-path',
    'crates/languages-wasm/Cargo.toml',
  ],
  { cwd: root, stdio: 'inherit', env: { ...process.env, ...reproducible.env, CARGO_TARGET_DIR: cargoTarget } },
)
if (result.error) throw result.error
if (result.status !== 0) process.exit(result.status ?? 1)
const built = resolve(cargoTarget, 'wasm32-unknown-unknown/release/languages_wasm.wasm')
const wasm = optimizeWasm(built)
if (process.argv.includes('--candidate-only')) {
  if (!WebAssembly.validate(wasm)) throw new Error('Invalid language candidate')
  const file = resolve(cargoTarget, 'wasm32-unknown-unknown/release/language-candidate.wasm')
  writeFileSync(file, wasm)
  console.log('Unpublished language candidate', file)
} else {
  mkdirSync(output, { recursive: true })
  mkdirSync(publicWasm, { recursive: true })
  packLanguageKernel(wasm, output, publicWasm)
}
