// The host-only optimizer reads the WASM from stdin and emits a validated
// module on stdout. Keep the Cargo build isolated from wasm32 and its flags.
import { spawnSync } from 'node:child_process'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const root = fileURLToPath(new URL('../../', import.meta.url))

export function outlineWasm(input, limit) {
  if (!Number.isSafeInteger(limit) || limit < 0) throw new RangeError('Expected a non-negative module size limit')
  if (input.byteLength <= limit) return input
  const env = { ...process.env }
  for (const key of ['RUSTFLAGS', 'CARGO_ENCODED_RUSTFLAGS', 'CARGO_BUILD_TARGET']) delete env[key]
  const result = spawnSync(
    'cargo',
    [
      'run',
      '--quiet',
      '--release',
      '--locked',
      '--manifest-path',
      resolve(root, 'tools/wasm-outline/Cargo.toml'),
      '--target-dir',
      resolve(root, 'crates/target/wasm-outline'),
      '--',
      String(limit),
    ],
    { cwd: root, env, input, maxBuffer: Math.max(input.byteLength * 2, 8 * 1024 * 1024) },
  )
  if (result.error) throw result.error
  if (result.status !== 0) {
    throw new Error(`WASM outlining failed (${result.signal ?? result.status}) ${result.stderr.toString().trim()}`)
  }
  const output = result.stdout
  const before = new WebAssembly.Module(input)
  const after = new WebAssembly.Module(output)
  const contract = m => JSON.stringify([WebAssembly.Module.imports(m), WebAssembly.Module.exports(m)])
  if (contract(before) !== contract(after)) throw new Error('WASM outlining changed the module interface')
  return output.byteLength < input.byteLength ? output : input
}
