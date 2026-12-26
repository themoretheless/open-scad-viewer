/** MGV1: bounded, versioned, little-endian values. No JSON text at the WASM boundary. */
const LIMIT = 32 * 1024 * 1024
const encoder = new TextEncoder()
const decoder = new TextDecoder('utf-8', { fatal: true })

/** Typed numeric arrays encode exactly like the equivalent plain array (tag 5, per-element
 * numbers), so callers can hand scene-owned Float32Array/Uint32Array views straight to the
 * kernel boundary without a temporary number[] copy. DataView and BigInt views are rejected. */
const isFlatNumberView = (v: unknown): v is ArrayBufferView & { length: number } =>
  ArrayBuffer.isView(v) && !(v instanceof DataView) && !(v instanceof BigInt64Array) && !(v instanceof BigUint64Array)

const isUnsignedIntView = (v: unknown): v is Uint32Array | Uint16Array | Uint8Array | Uint8ClampedArray =>
  v instanceof Uint32Array || v instanceof Uint16Array || v instanceof Uint8Array || v instanceof Uint8ClampedArray

const isSignedIntView = (v: unknown): v is Int32Array | Int16Array | Int8Array =>
  v instanceof Int32Array || v instanceof Int16Array || v instanceof Int8Array

/** Per-key hints: arrays of numeric triples decode directly into flat typed arrays. */
export type BinaryTripleHints = Readonly<Record<string, 'f64' | 'u8' | 'u32'>>

let sharedBuf = new Uint8Array(65536)
let sharedView = new DataView(sharedBuf.buffer)
let sharedBusy = false

// Published MGV1 readers only support scalar tags. Use dense arrays only
// when the receiving decoder is known to support tags 9 and 10.
export function encodeBinary(value: unknown, { denseArrays = false } = {}): Uint8Array {
  // Repeated schema keys dominate CAD packets; cache only bounded keys for this call.
  const encodedKeys = new Map<string, Uint8Array>()
  const useShared = !sharedBusy
  if (useShared) sharedBusy = true
  let data = useShared ? sharedBuf : new Uint8Array(4096)
  let view = useShared ? sharedView : new DataView(data.buffer)
  let offset = 4
  let nodes = 0
  data[0] = 77
  data[1] = 71
  data[2] = 86
  data[3] = 49

  const reserve = (n: number) => {
    if (n > LIMIT - offset) throw new Error('Binary size limit')
    if (offset + n > data.length) {
      const next = new Uint8Array(Math.min(LIMIT, Math.max(offset + n, data.length * 2)))
      next.set(data.subarray(0, offset))
      data = next
      view = new DataView(data.buffer)
      if (useShared) {
        sharedBuf = data
        sharedView = view
      }
    }
  }
  const byte = (n: number) => {
    reserve(1)
    data[offset++] = n
  }
  const count = (n: number) => {
    reserve(4)
    view.setUint32(offset, n, true)
    offset += 4
  }
  const putNumber = (v: number) => {
    if (!Number.isFinite(v)) throw new Error('Nonfinite binary number')
    const integer = Number.isSafeInteger(v) && !Object.is(v, -0)
    if (!integer) {
      data[offset] = 3
      view.setFloat64(offset + 1, v, true)
      offset += 9
      return
    }
    data[offset] = v >= 0 ? 7 : 8
    const high = Math.floor(v / 4294967296)
    const low = v - high * 4294967296
    view.setUint32(offset + 1, low >>> 0, true)
    view.setInt32(offset + 5, high | 0, true)
    offset += 9
  }
  const put = (v: unknown, depth: number, key = false) => {
    if (depth > 128 || ++nodes > 4_000_000) throw new Error('Binary nesting or item limit')
    if (v === null) {
      byte(0)
      return
    }
    if (v === false) {
      byte(1)
      return
    }
    if (v === true) {
      byte(2)
      return
    }
    if (typeof v === 'number') {
      reserve(9)
      putNumber(v)
      return
    }
    if (typeof v === 'string') {
      let bytes = key ? encodedKeys.get(v) : undefined
      if (!bytes) {
        bytes = encoder.encode(v)
        if (key && v.length <= 128 && encodedKeys.size < 256) encodedKeys.set(v, bytes)
      }
      reserve(5 + bytes.length)
      data[offset] = 4
      view.setUint32(offset + 1, bytes.length, true)
      data.set(bytes, offset + 5)
      offset += 5 + bytes.length
      return
    }
    const floats = v instanceof Float32Array || v instanceof Float64Array
    const unsigned = isUnsignedIntView(v)
    if (unsigned || floats || isSignedIntView(v)) {
      const len = v.length
      if (len > 0 && (depth + 1 > 128 || nodes + len > 4_000_000)) throw new Error('Binary nesting or item limit')
      nodes += len
      const dense = denseArrays && len >= 8 && (unsigned || floats)
      const stride = dense ? (unsigned ? 4 : 8) : 9
      reserve(5 + len * stride)
      data[offset] = dense ? (unsigned ? 10 : 9) : 5
      view.setUint32(offset + 1, len, true)
      offset += 5
      if (dense && unsigned) {
        for (let i = 0; i < len; i++, offset += 4) view.setUint32(offset, v[i] ?? 0, true)
      } else if (dense) {
        for (let i = 0; i < len; i++, offset += 8) {
          const x = v[i] ?? 0
          if (!Number.isFinite(x)) throw new Error('Nonfinite binary number')
          view.setFloat64(offset, x, true)
        }
      } else if (floats) {
        for (let i = 0; i < len; i++) putNumber(v[i] ?? 0)
      } else {
        for (let i = 0; i < len; i++, offset += 9) {
          const x = v[i] ?? 0
          data[offset] = x >= 0 ? 7 : 8
          view.setUint32(offset + 1, x, true)
          view.setInt32(offset + 5, x >= 0 ? 0 : -1, true)
        }
      }
      return
    }
    if (Array.isArray(v) || isFlatNumberView(v)) {
      const items = v as ArrayLike<unknown>
      const len = items.length
      byte(5)
      count(len)
      for (let i = 0; i < len; i++) put(items[i], depth + 1)
      return
    }
    if (typeof v === 'object' && v) {
      reserve(5)
      data[offset] = 6
      const countOffset = offset + 1
      offset += 5
      const keys = Object.keys(v)
      const rec = v as Record<string, unknown>
      let written = 0
      for (let i = 0; i < keys.length; i++) {
        const k = keys[i]
        if (k === undefined) continue
        const item = rec[k]
        if (item === undefined) continue
        written++
        put(k, depth + 1, true)
        put(item, depth + 1)
      }
      view.setUint32(countOffset, written, true)
      return
    }
    throw new Error('Unsupported binary value')
  }

  try {
    put(value, 0)
    return data.slice(0, offset)
  } finally {
    if (useShared) sharedBusy = false
  }
}

/** Field names repeat in every record of a CAD answer. One slot per hash keeps the last
 * short name with its exact bytes, so the memory is bounded and a hit needs no UTF-8 pass. */
const KEY_SLOTS = 1024
const MAX_CACHED_KEY = 48
const cachedKeys = new Array<{ bytes: Uint8Array; text: string } | undefined>(KEY_SLOTS).fill(undefined)
function readKey(data: Uint8Array, start: number, length: number): string {
  if (!length || length > MAX_CACHED_KEY) return decoder.decode(data.subarray(start, start + length))
  let hash = length
  for (let i = 0; i < length; i++) hash = (Math.imul(hash, 31) + data[start + i]!) | 0
  const slot = (hash ^ (hash >>> 15)) & (KEY_SLOTS - 1)
  const known = cachedKeys[slot]
  if (known && known.bytes.length === length) {
    let i = 0
    while (i < length && known.bytes[i] === data[start + i]) i++
    if (i === length) return known.text
  }
  const bytes = data.slice(start, start + length)
  const text = decoder.decode(bytes)
  cachedKeys[slot] = { bytes, text }
  return text
}

export function decodeBinary(data: Uint8Array, hints?: BinaryTripleHints): unknown {
  if (data.length > LIMIT || data.length < 4 || data[0] !== 77 || data[1] !== 71 || data[2] !== 86 || data[3] !== 49) {
    throw new Error('Invalid binary header or size')
  }
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength)
  let offset = 4
  let nodes = 0
  const need = (n: number) => {
    if (n > data.length - offset) throw new Error('Truncated binary value')
  }
  const count = () => {
    need(4)
    const n = view.getUint32(offset, true)
    offset += 4
    return n
  }
  // Fast path for the fixed 32-byte rows written by the photo adapter; any deviation rewinds to the generic walk.
  const triples = (n: number, kind: 'f64' | 'u8' | 'u32') => {
    if (n > (4_000_000 - nodes) / 4) throw new Error('Binary item limit')
    const start = offset
    if (n * 32 > data.length - offset) return undefined
    const out: Float64Array | Uint8Array | Uint32Array =
      kind === 'f64' ? new Float64Array(n * 3) : kind === 'u8' ? new Uint8Array(n * 3) : new Uint32Array(n * 3)
    for (let i = 0; i < n; i++) {
      if (data[offset] !== 5 || view.getUint32(offset + 1, true) !== 3) {
        offset = start
        return undefined
      }
      offset += 5
      for (let j = 0; j < 3; j++) {
        const tag = data[offset++]
        if (kind === 'f64') {
          if (tag === 3) {
            out[i * 3 + j] = view.getFloat64(offset, true)
            offset += 8
          } else if (tag === 0) {
            out[i * 3 + j] = NaN
          } else {
            offset = start
            return undefined
          }
        } else {
          if (tag !== 7) {
            offset = start
            return undefined
          }
          const low = view.getUint32(offset, true)
          const high = view.getUint32(offset + 4, true)
          offset += 8
          if (high !== 0 || (kind === 'u8' && low > 255)) {
            offset = start
            return undefined
          }
          out[i * 3 + j] = low
        }
      }
    }
    nodes += n * 4
    return out
  }
  const readNumber = (tag: number) => {
    need(8)
    const n =
      tag === 3
        ? view.getFloat64(offset, true)
        : view.getUint32(offset, true) +
          (tag === 7 ? view.getUint32(offset + 4, true) : view.getInt32(offset + 4, true)) * 4294967296
    offset += 8
    if (!Number.isFinite(n) || (tag !== 3 && !Number.isSafeInteger(n))) throw new Error('Invalid binary number')
    return n
  }
  const get = (depth: number, hint?: 'f64' | 'u8' | 'u32'): unknown => {
    if (depth > 128 || ++nodes > 4_000_000) throw new Error('Binary nesting or item limit')
    need(1)
    const tag = data[offset++]
    if (tag === 0) return null
    if (tag === 1) return false
    if (tag === 2) return true
    if (tag === 3 || tag === 7 || tag === 8) return readNumber(tag)
    if (tag === 4) {
      const n = count()
      need(n)
      const s = decoder.decode(data.subarray(offset, offset + n))
      offset += n
      return s
    }
    // Compact numeric arrays (writer tags 9/10): dense float/id payloads carry
    // no per-element tags, so one tight loop replaces the generic element walk.
    if (tag === 9) {
      const n = count()
      need(n * 8)
      if (n > 4_000_000 - nodes) throw new Error('Binary item limit')
      const out = new Array<number>(n)
      for (let i = 0; i < n; i++) {
        const value = view.getFloat64(offset + i * 8, true)
        if (!Number.isFinite(value)) throw new Error('Invalid binary number')
        out[i] = value
      }
      offset += n * 8
      nodes += n
      return out
    }
    if (tag === 10) {
      const n = count()
      need(n * 4)
      if (n > 4_000_000 - nodes) throw new Error('Binary item limit')
      const out = new Array<number>(n)
      for (let i = 0; i < n; i++) out[i] = view.getUint32(offset + i * 4, true)
      offset += n * 4
      nodes += n
      return out
    }
    if (tag === 5 || tag === 6) {
      const n = count()
      if (n > data.length - offset || n > 4_000_000 - nodes) throw new Error('Binary item limit')
      if (tag === 5) {
        if (hint) {
          const flat = triples(n, hint)
          if (flat) return flat
        }
        const out = new Array<unknown>(n)
        // A numeric prefix has a fixed stride. Commit its node count before
        // returning to recursive decoding at the first non-numeric element.
        let i = 0
        if (depth < 128 && n * 9 <= data.length - offset) {
          for (; i < n; i++) {
            const item = data[offset]
            if (item !== 3 && item !== 7 && item !== 8) break
            offset++
            out[i] = readNumber(item)
          }
          nodes += i
        }
        for (; i < n; i++) out[i] = get(depth + 1)
        return out
      }
      const out: Record<string, unknown> = {}
      for (let i = 0; i < n; i++) {
        if (depth >= 128 || ++nodes > 4_000_000) throw new Error('Binary nesting or item limit')
        need(1)
        if (data[offset++] !== 4) throw new Error('Invalid or duplicate binary object key')
        const length = count()
        need(length)
        const k = readKey(data, offset, length)
        offset += length
        if (Object.hasOwn(out, k)) throw new Error('Invalid or duplicate binary object key')
        const val = get(depth + 1, hints?.[k])
        if (k === '__proto__') {
          Object.defineProperty(out, k, { value: val, enumerable: true, writable: true, configurable: true })
        } else {
          out[k] = val
        }
      }
      return out
    }
    throw new Error('Invalid binary tag')
  }
  const value = get(0)
  if (offset !== data.length) throw new Error('Trailing binary data')
  return value
}
