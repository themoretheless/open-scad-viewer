import {reproducibleCargo} from './reproducible-cargo.mjs'

// Release WASM has typed public diagnostics and separate debug builds. Removing
// compiler panic locations helps preserve the bounded delivery size without changing
// operations, source-language spans or native profiles. The pinned nightly
// toolchain supports this flag; keep all inherited build flags and path remaps.
//
// Without aborting on panic directly and outlining repeated IR, current sources
// exceed the 20 MiB browser limit after every wasm-opt pass. A panic traps either
// way: the kernel installs no panic hook and never unwinds.
const SIZE_FLAGS = ['-Zunstable-options', '-Cpanic=immediate-abort', '-Cllvm-args=-ir-outliner']

export function geometryKernelCargo(root, env = process.env) {
  const inherited = env.CARGO_ENCODED_RUSTFLAGS
    ? env.CARGO_ENCODED_RUSTFLAGS.split('\x1f')
    : env.RUSTFLAGS ? env.RUSTFLAGS.split(/\s+/u).filter(Boolean) : []
  const extra = SIZE_FLAGS.filter(flag => !inherited.includes(flag))
  return reproducibleCargo(root, {...env,
    CARGO_ENCODED_RUSTFLAGS: [...inherited, ...extra, '-Zlocation-detail=none'].join('\x1f'),
  })
}
