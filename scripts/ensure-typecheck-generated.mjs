// Fast pretypecheck hook: ensures generated TS/JS modules exist without
// triggering a multi-minute release Rust WASM rebuild or overwriting admitted
// runtime kernels when developers edit crates/*.rs.
import { spawnSync } from 'node:child_process'
import { existsSync, statSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../', import.meta.url))

const REQUIRED_GENERATED_MODULES = [
  'src/generated/forma-solid/solid.js',
  'src/generated/vr-core/bytes.ts',
  'src/generated/wasm-brotli/bytes.ts',
  'src/generated/geometry-kernels/bytes.ts',
  'src/generated/geometry-kernels/identity.ts',
  'src/generated/language-kernel/bytes.ts',
  'src/generated/language-kernel/identity.ts',
  'src/generated/photogrammetry/bytes.ts',
  'src/generated/harfbuzz/bytes.ts',
]

const allPresent = REQUIRED_GENERATED_MODULES.every(rel => {
  const full = resolve(root, rel)
  return existsSync(full) && statSync(full).size > 0
})

if (!allPresent) {
  for (const [cmd, args] of [
    [process.execPath, [resolve(root, 'scripts/build-forma-solid.mjs')]],
    [process.execPath, ['--import', 'tsx', resolve(root, 'scripts/prepare-dev-runtime.mts')]],
    [process.execPath, [resolve(root, 'scripts/materialize-qualification-kernels.mjs')]],
  ]) {
    const res = spawnSync(cmd, args, { cwd: root, stdio: 'inherit' })
    if (res.error) throw res.error
    if (res.status !== 0) process.exit(res.status ?? 1)
  }
}
