# geometry-wasm

Browser shell of the geometry linear-memory ABI: a thin `cdylib` that
re-exports the `geometry-bridge` core (`abi`) for `wasm32-unknown-unknown`.
The module must stay import-free (enforced by
`scripts/build-geometry-kernels.mjs`, which embeds the artifact into
`src/generated/geometry-kernels/`).

```sh
node scripts/build-geometry-kernels.mjs
```

The module exports one empty slot instead of an import: the table `abi_host` of
one function `(stage: i32, length: i32, percent: i32) -> i32`. A host that
watches long operations puts a function of its own there and calls
`abi_watch(1)`. The kernel then tells it the name of the stage and the whole
percents behind it, and ends the operation with `NURBS_CANCELLED` when the
answer is 0. Nothing is told while `abi_watch` is off, so a host that never
fills the slot needs to know nothing about it. The shell also counts the bytes
its allocator holds: an operation that would need more than 2 GiB is refused.

The TypeScript host bindings live in `src/kernel/geometry/`. Responses come
back as packed u64 (`len << 32 | ptr`), sound only because wasm32 linear
memory pointers fit 32 bits.
