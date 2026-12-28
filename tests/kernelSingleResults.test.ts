import { describe, expect, it } from 'vitest'
import geometry from '../src/generated/geometry-kernels/bytes'
import language from '../src/generated/language-kernel/bytes'
import { unpackBrotliWasmBase64 } from '../src/kernel/wasmBrotliPacking'

/** The most values a function type of the module returns. */
function mostResults(bytes: Uint8Array): number {
  let at = 8
  const number = () => {
    let value = 0
    for (let shift = 0; ; shift += 7) {
      const byte = bytes[at++]
      value |= (byte & 127) << shift
      if (byte < 128) return value
    }
  }
  while (bytes[at] !== 1) {
    at++
    const size = number()
    at += size
  }
  at++
  number()
  let most = 0
  for (let left = number(); left > 0; left--) {
    expect(bytes[at++]).toBe(0x60)
    const parameters = number()
    at += parameters
    const results = number()
    at += results
    most = Math.max(most, results)
  }
  return most
}

describe('functions of the shipped kernels', () => {
  // An x64 engine passes the third result over the stack, where a pointer trapped in Node 20.
  it.each([
    ['geometry', geometry],
    ['language', language],
  ])('return one value at most (%s)', (_name, packed) => {
    expect(mostResults(unpackBrotliWasmBase64(packed))).toBe(1)
  })
})
