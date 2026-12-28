import { createHash } from 'node:crypto'
import { spawnSync } from 'node:child_process'
import { mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { buildWasmBrotli } from './build-wasm-brotli.mjs'
import {
  compactAdjacentWasmTables,
  compactWasmByteFrequencies,
  compactWasmTables,
  pruneEmptyWasmSegments,
} from './compact-wasm-tables.mjs'
import { geometryKernelCargo } from './geometry-kernel-cargo.mjs'
import { packGeometryKernel } from './pack-geometry-kernel.mjs'
import { optimizeWasm, optimizeWasmAsync } from './wasm-optimize.mjs'
import { outlineWasm } from './wasm-compaction/outline.mjs'

const MAX_KERNEL_BYTES = 24 * 1024 * 1024
const root = fileURLToPath(new URL('../', import.meta.url))
const output = resolve(root, 'src/generated/geometry-kernels')
const publicWasm = resolve(root, 'public/wasm')
const cargoTarget = resolve(root, 'crates/target')

// Candidates can be exercised through the raw ABI without replacing the
// qualified browser files or regenerating any delivery metadata.
const compileOnly = process.argv.includes('--compile-only')
const candidateOnly = process.argv.includes('--candidate-only')
if (candidateOnly && compileOnly) throw new Error('Specify either --candidate-only or --compile-only')
if (!compileOnly && !candidateOnly) buildWasmBrotli(root, cargoTarget)

// Debug symbol names are not used by the browser bridge. The existing
// native optimization profile remains unchanged. WASM defaults to the size profile;
// explicit hot-kernel package profiles remain authoritative. BRep uses the size profile
// only in this WASM build; native release retains its measured hot-loop profile.
// The JSON/ABI bridge also uses the size profile; its native profile is unchanged.
// Pin CARGO_TARGET_DIR so an inherited sandbox/cache target cannot pack a stale wasm.
// Remap source paths so every machine packs the same bytes (see reproducible-cargo.mjs).
const reproducible = geometryKernelCargo(root)
const browserSizePackages = [
  'planar-geometry',
  'sdf-core',
  'subdivision-core',
  'mesh-io',
  'cad-predicates',
  'mesh-section',
  'mesh-query',
  'mesh-topology',
  'polygon-core',
]
const browserSizeFlags = browserSizePackages.flatMap(name => [
  '--config',
  `profile.release.package.${name}.opt-level="z"`,
])
const result = spawnSync(
  'cargo',
  [
    'build',
    '-Zbuild-std=std,panic_abort',
    '-Zbuild-std-features=backtrace,panic-unwind,optimize_for_size',
    '--features',
    'geometry-bridge/compact-object-fields',
    '--locked',
    '--release',
    '--config',
    'profile.release.opt-level="z"',
    '--config',
    'profile.release.strip="symbols"',
    '--config',
    'profile.release.package.brep-core.opt-level="z"',
    '--config',
    'profile.release.package.geometry-bridge.opt-level="z"',
    '--config',
    'profile.release.package.nurbs-core.opt-level="z"',
    '--config',
    'profile.release.package.nurbs-numerics.opt-level="z"',
    '--config',
    'profile.release.package.nurbs-geometry.opt-level="z"',
    '--config',
    'profile.release.package.nurbs-foundation.opt-level="z"',
    ...browserSizeFlags,
    ...reproducible.args,
    '--target',
    'wasm32-unknown-unknown',
    '--manifest-path',
    'crates/geometry-wasm/Cargo.toml',
  ],
  { cwd: root, stdio: 'inherit', env: { ...process.env, ...reproducible.env, CARGO_TARGET_DIR: cargoTarget } },
)
if (result.error) throw result.error
if (result.status !== 0) process.exit(result.status ?? 1)
if (compileOnly) process.exit(0)

const built = resolve(cargoTarget, 'wasm32-unknown-unknown/release/geometry_wasm.wasm')

// Repeated straight-line code goes into shared helpers. Later passes can share
// code inside those helpers. Stop at the delivery limit, at a fixed point, or
// after three passes.
function outlined(input) {
  let wasm = input
  for (let pass = 0; pass < 3 && wasm.length > MAX_KERNEL_BYTES; pass++) {
    const next = outlineWasm(wasm, MAX_KERNEL_BYTES)
    if (next.length >= wasm.length) break
    console.log(`WASM outline ${wasm.length} -> ${next.length} bytes`)
    wasm = next
  }
  return wasm
}

const optimized = optimizeWasm(built)
// Outlining one -Oz pass is minutes shorter than the passes below, and its
// result packs smaller for the browser.
let wasm = outlined(compactWasmTables(optimized))
if (wasm.length > MAX_KERNEL_BYTES) {
  const initialFold = optimizeWasm(built, { mergeSimilar: true, foldCode: true })
  const [second, refoldRaw, stackBytes] = await Promise.all([
    optimizeWasmAsync(built, { input: optimized }),
    optimizeWasmAsync(built, { input: initialFold, mergeSimilar: true, foldCode: true }),
    optimizeWasmAsync(built, { input: initialFold, foldCode: true, mergeSimilar: true, stack: true }),
  ])
  const next = compactWasmTables(second)
  if (next.length < wasm.length) wasm = next
  if (wasm.length > MAX_KERNEL_BYTES) {
    const [mergedRaw, foldedRaw] = await Promise.all([
      optimizeWasmAsync(built, { input: second, mergeSimilar: true }),
      optimizeWasmAsync(built, { input: second, mergeSimilar: true, foldCode: true }),
    ])
    const merged = compactWasmTables(mergedRaw)
    if (merged.length < wasm.length) wasm = merged
    if (wasm.length > MAX_KERNEL_BYTES) {
      const folded = compactWasmTables(foldedRaw)
      if (folded.length < wasm.length) wasm = folded
      if (wasm.length > MAX_KERNEL_BYTES) {
        const refold = compactWasmTables(refoldRaw)
        if (refold.length < wasm.length) wasm = refold
        if (wasm.length > MAX_KERNEL_BYTES) {
          const stack = compactWasmTables(stackBytes)
          if (stack.length < wasm.length) wasm = stack
          if (wasm.length > MAX_KERNEL_BYTES) {
            const adjacent = pruneEmptyWasmSegments(compactAdjacentWasmTables(stackBytes))
            if (adjacent.length < wasm.length) wasm = adjacent
            if (wasm.length > MAX_KERNEL_BYTES) wasm = compactWasmByteFrequencies(wasm)
          }
        }
      }
    }
  }
}

// Immutable globals can encode repeated large constants more compactly than
// repeating their immediates. Keep the smaller validated module.
if (wasm.length > MAX_KERNEL_BYTES) {
  const hoisted = optimizeWasm(built, { input: wasm, hoistConstantsOnly: true })
  if (hoisted.length < wasm.length) wasm = hoisted
}
// Constant hoisting exposes new local redundancy; one final bounded -Oz pass
// can realize it without changing the native profile or the ABI.
if (wasm.length > MAX_KERNEL_BYTES) {
  const polished = compactWasmTables(optimizeWasm(built, { input: wasm }))
  if (polished.length < wasm.length) wasm = polished
}

wasm = outlined(wasm)

console.log(
  `geometry-kernels artifact: sha256=${createHash('sha256').update(wasm).digest('hex')} bytes=${wasm.byteLength}`,
)
if (candidateOnly) {
  if (!WebAssembly.validate(wasm)) throw new Error('Invalid candidate WASM')
  const path = resolve(cargoTarget, 'wasm32-unknown-unknown/release/geometry-candidate.wasm')
  writeFileSync(path, wasm)
  console.log('Unpublished candidate', path)
  if (wasm.byteLength > MAX_KERNEL_BYTES) {
    throw new Error(`Candidate is ${wasm.byteLength - MAX_KERNEL_BYTES} bytes above the browser limit`)
  }
} else {
  mkdirSync(output, { recursive: true })
  mkdirSync(publicWasm, { recursive: true })
  for (const file of ['kernel.js', 'kernel.d.ts', 'kernel_bg.wasm.d.ts']) rmSync(resolve(output, file), { force: true })
  packGeometryKernel(wasm, output, publicWasm)
}
