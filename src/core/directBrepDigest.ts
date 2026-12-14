import { sha256Hex } from './sha256'

/** Matches bridge-cad/direct/history/digest.rs. This binds a worker reply
 * to its journal and detects accidental changes. It is not a signature. */
export function directBrepDigest(parent: string, value: unknown, result: string) {
  const limit = 32 * 1024 * 1024
  const encoder = new TextEncoder()
  let bytes = new Uint8Array(1024),
    view = new DataView(bytes.buffer),
    offset = 0
  function reserve(n: number) {
    const need = offset + n
    if (need > limit) throw Error('Direct history exceeds the digest budget.')
    if (need > bytes.length) {
      const next = new Uint8Array(Math.min(limit, Math.max(need, 2 * bytes.length)))
      next.set(bytes)
      view = new DataView(next.buffer)
      bytes = next
    }
  }
  function byte(n: number) {
    reserve(1)
    bytes[offset++] = n
  }
  function count(n: number) {
    reserve(8)
    view.setUint32(offset, n, true)
    offset += 8
  }
  const words = new Map<string, Uint8Array>()
  function text(s: string) {
    if (s.length > limit) throw Error('Oversized journal string.')
    let utf8 = words.get(s)
    if (!utf8) {
      utf8 = encoder.encode(s)
      if (s.length < 64 && words.size < 512) words.set(s, utf8)
    }
    count(utf8.length)
    reserve(utf8.length)
    bytes.set(utf8, offset)
    offset += utf8.length
  }
  function feed(x: unknown, depth: number) {
    if (depth > 64) throw Error('Direct history is too deep.')
    if (x === null) byte(0)
    else if (typeof x === 'boolean') {
      byte(1)
      byte(x ? 1 : 0)
    } else if (typeof x === 'number' && Number.isFinite(x)) {
      byte(2)
      reserve(8)
      view.setFloat64(offset, x === 0 ? 0 : x, true)
      offset += 8
    } else if (typeof x === 'string') {
      byte(3)
      text(x)
    } else if (Array.isArray(x)) {
      byte(4)
      count(x.length)
      for (const item of x) feed(item, depth + 1)
    } else if (typeof x === 'object' && !ArrayBuffer.isView(x)) {
      const keys = Object.keys(x).sort()
      byte(5)
      count(keys.length)
      for (const k of keys) {
        // The model and edit wire formats have ASCII field and ID keys.
        if (/[^\x20-\x7e]/.test(k)) throw Error('Invalid direct history field.')
        text(k)
        feed((x as Record<string, unknown>)[k], depth + 1)
      }
    } else throw Error('Invalid direct history value.')
  }
  text('direct-brep/1')
  text(parent)
  feed(value, 0)
  text(result)
  return sha256Hex(bytes.subarray(0, offset))
}
