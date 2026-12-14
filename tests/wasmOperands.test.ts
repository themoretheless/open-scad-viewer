import { it, expect } from 'vitest'
import { brotliCompressSync } from 'node:zlib'
import { unpackBrotliWasm } from '../src/kernel/wasmBrotliPacking'
import { restoreOperands } from '../src/kernel/wasmOperands.mjs'
import { separateOperands } from '../scripts/wasm-compaction/operands.mjs'
import { encodeSeptBase118 } from '../scripts/wasm-base91.mjs'
import { verifyPackedWasmChunk } from '../scripts/verify-packed-wasm.mjs'

function pack(input: Buffer) {
  const { header, bytes } = separateOperands(input)
  const payload = brotliCompressSync(bytes)
  const base = Buffer.alloc(13)
  base.writeUInt32LE(input.length + 0x80000000)
  base[4] = 1
  base.writeUInt32LE(input.length, 5)
  base.writeUInt32LE(payload.length + header.length + 0x80000000, 9)
  return Buffer.concat([base, header, payload])
}

it('reverses the byte filter even inside an instruction or a continued LEB field', () => {
  let state = 945
  const row = Buffer.from([
    32, 7, 33, 0x80, 0x81, 12, 65, 255, 0, 62, 0x83, 0, 0x81, 56, 34, 128, 255, 0x80, 36, 40, 1, 3,
  ])
  const source = Buffer.concat([
    row,
    Buffer.alloc(4096).map(() => {
      state = (Math.imul(state, 1664525) + 1013904223) >>> 0
      return state >>> 24
    }),
  ])
  for (let n = 1; n <= source.length; n += n < row.length ? 1 : 119) {
    const view = source.subarray(0, n)
    const { header, bytes } = separateOperands(view)
    const restored = Buffer.alloc(n)
    restoreOperands(bytes, header, restored)
    expect(restored.equals(view)).toBe(true)
  }
})

it('decodes filtered streams with the browser and package verifier and refuses a corrupt channel directory', () => {
  // One exported function returns the local value 66.
  const original = Buffer.from(
    '0061736d010000000105016000017f03020100070501016600000a0d010b01017f41c200210020000b',
    'hex',
  )
  const pkg = pack(original)
  const bytes = unpackBrotliWasm(pkg)
  expect(Buffer.from(bytes)).toEqual(original)
  expect((new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports.f as () => number)()).toBe(66)
  const check = (x: Buffer) => verifyPackedWasmChunk(`export default '${encodeSeptBase118(x)}'`, original, 'code')
  expect(check(pkg)).toBe(original.length)
  for (const [index, val] of [
    [13, 0],
    [13, original.length + 1],
    [17, 1],
    [21, 1],
    [13, 2],
  ] as const) {
    const broken = Buffer.from(pkg)
    broken.writeUInt32LE(val, index)
    expect(() => unpackBrotliWasm(broken)).toThrow()
    expect(() => check(broken)).toThrow()
  }
})
