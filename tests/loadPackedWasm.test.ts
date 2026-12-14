import { createHash } from 'node:crypto'
import { deflateRawSync } from 'node:zlib'
import { afterEach, expect, it, vi } from 'vitest'
import { loadPackedWasm } from '../src/kernel/loadPackedWasm'
import { assertVerifiedWasmModule } from '../src/kernel/wasmArtifact'

const moduleBytes = Buffer.from([0, 97, 115, 109, 1, 0, 0, 0])
const expected = { byteLength: moduleBytes.length, sha256: createHash('sha256').update(moduleBytes).digest('hex') }
const packed = Buffer.concat([Buffer.from([8, 0, 0, 0]), deflateRawSync(moduleBytes)])

function reply(bytes: Uint8Array, status = 200) {
  vi.stubGlobal('fetch', async () => new Response(new Uint8Array(bytes), { status }))
}
afterEach(() => vi.unstubAllGlobals())

it('validates the decoded module before passing it to wasm-bindgen', async () => {
  reply(packed)
  const module = await loadPackedWasm('test.bin', packed.length, expected)
  assertVerifiedWasmModule(module, expected)
  expect(await WebAssembly.instantiate(module)).toBeInstanceOf(WebAssembly.Instance)
})

it('refuses invalid status, excess bytes, short bodies and forged size headers', async () => {
  for (const bytes of [packed.subarray(1), Buffer.concat([packed, packed]), Buffer.from(packed).fill(255, 0, 4)]) {
    reply(bytes)
    await expect(loadPackedWasm('test.bin', packed.length, expected)).rejects.toThrow()
  }
  reply(packed, 404)
  await expect(loadPackedWasm('test.bin', packed.length, expected)).rejects.toThrow()
})

it('rejects a different decoded artifact even when the sizes match', async () => {
  reply(packed)
  await expect(loadPackedWasm('test.bin', packed.length, { ...expected, sha256: '0'.repeat(64) })).rejects.toThrow(
    /SHA-256/,
  )
})
