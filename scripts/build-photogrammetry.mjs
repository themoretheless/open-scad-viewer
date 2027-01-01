import { packPhotogrammetry } from './pack-photogrammetry.mjs'
import { spawnSync } from 'node:child_process'
import { mkdirSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { resolve } from 'node:path'
import { buildWasmBrotli } from './build-wasm-brotli.mjs'
import { reproducibleCargo } from './reproducible-cargo.mjs'
const root = fileURLToPath(new URL('../', import.meta.url))
const cargoTarget = resolve(root, 'crates/target')
if (process.env.OSV_WASM_BROTLI_BUILT_IN_BATCH !== '1') buildWasmBrotli(root, cargoTarget)
// Without compiler panic locations the module is smaller and carries no paths of
// the machine that built it. Messages for the user do not come from panics.
const inherited = process.env.CARGO_ENCODED_RUSTFLAGS?.split('\x1f') ?? process.env.RUSTFLAGS?.split(/\s+/u) ?? []
const reproducible = reproducibleCargo(root, {
  ...process.env,
  CARGO_ENCODED_RUSTFLAGS: [...inherited.filter(Boolean), '-Zlocation-detail=none'].join('\x1f'),
})
const result = spawnSync(
  'cargo',
  [
    'build',
    '--locked',
    '--release',
    ...reproducible.args,
    '--target',
    'wasm32-unknown-unknown',
    '--manifest-path',
    'crates/photogrammetry-wasm/Cargo.toml',
  ],
  { cwd: root, stdio: 'inherit', env: { ...process.env, ...reproducible.env, CARGO_TARGET_DIR: cargoTarget } },
)
if (result.error) throw result.error
if (result.status !== 0) process.exit(result.status ?? 1)
const bytes = readFileSync(resolve(root, 'crates/target/wasm32-unknown-unknown/release/photogrammetry_wasm.wasm'))
const folder = resolve(root, 'src/generated/photogrammetry')
mkdirSync(folder, { recursive: true })
const publicWasm = resolve(root, 'public/wasm')
mkdirSync(publicWasm, { recursive: true })
packPhotogrammetry(bytes, folder, publicWasm)
