import { separateOperands } from './wasm-compaction/operands.mjs'
import { restoreOperands } from '../src/kernel/wasmOperands.mjs'
import { writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { MessageChannel, receiveMessageOnPort, Worker } from 'node:worker_threads'
import { brotliCompressSync, brotliDecompressSync, constants } from 'node:zlib'
import { wasmArtifactIdentityModule } from './wasm-artifact-identity.mjs'
import { encodeSeptBase118 } from './wasm-base91.mjs'
import { packStampHit, writePackStamp } from './wasm-pack-stamp.mjs'

const MAX_DECODED_STREAM = 16 * 1024 * 1024
const MAX_COMPRESSED_STREAM = 4 * 1024 * 1024
const PARALLEL_BYTE_THRESHOLD = 512 * 1024

const BROTLI_OPTIONS = {
  params: {
    [constants.BROTLI_PARAM_QUALITY]: 11,
    [constants.BROTLI_PARAM_LGWIN]: 24,
    [constants.BROTLI_PARAM_LGBLOCK]: 16,
    [constants.BROTLI_PARAM_MODE]: constants.BROTLI_MODE_FONT,
  },
}

const WORKER_SOURCE = `
const { workerData } = require('node:worker_threads');
const { brotliCompressSync, constants } = require('node:zlib');
const { chunks, signal, port } = workerData;
const params = {
  [constants.BROTLI_PARAM_QUALITY]: 11,
  [constants.BROTLI_PARAM_LGWIN]: 24,
  [constants.BROTLI_PARAM_LGBLOCK]: 16,
  [constants.BROTLI_PARAM_MODE]: constants.BROTLI_MODE_FONT,
};
try {
  const results = chunks.map(buf => brotliCompressSync(buf, { params }));
  port.postMessage({ ok: true, results });
} catch (err) {
  port.postMessage({ ok: false, message: err && err.message ? err.message : String(err) });
} finally {
  port.close();
  Atomics.store(signal, 0, 1);
  Atomics.notify(signal, 0);
}
`

function compressSingle(chunk) {
  return brotliCompressSync(chunk, BROTLI_OPTIONS)
}

function compressBatchSync(slices) {
  const totalBytes = slices.reduce((sum, slice) => sum + slice.length, 0)
  if (slices.length < 2 || totalBytes < PARALLEL_BYTE_THRESHOLD) {
    return slices.map(compressSingle)
  }
  const shared = new SharedArrayBuffer(4 * slices.length)
  const signals = slices.map((_, index) => new Int32Array(shared, index * 4, 1))
  const channels = slices.map(() => new MessageChannel())
  const workers = slices.map((slice, index) => {
    const copy = Uint8Array.prototype.slice.call(slice)
    const { port2 } = channels[index]
    return new Worker(WORKER_SOURCE, {
      eval: true,
      // This is a self-contained CommonJS program. Inheriting a caller's
      // --input-type=module can fail before it signals the blocked thread.
      execArgv: [],
      workerData: { chunks: [copy], signal: signals[index], port: port2 },
      transferList: [port2],
    })
  })
  try {
    const deadline = performance.now() + 15 * 60_000
    for (const signal of signals) {
      while (Atomics.load(signal, 0) === 0) {
        if (performance.now() >= deadline) throw new Error('Parallel Brotli worker did not finish')
        Atomics.wait(signal, 0, 0, 250)
      }
    }
    return channels.map(({ port1 }) => {
      try {
        const message = receiveMessageOnPort(port1)?.message
        if (!message?.ok) throw new Error(message?.message ?? 'Parallel Brotli worker failed')
        return Buffer.from(message.results[0])
      } finally {
        port1.close()
      }
    })
  } finally {
    for (const worker of workers) void worker.terminate()
  }
}

function splitToDecodedBound(chunk) {
  if (chunk.length <= MAX_DECODED_STREAM) return [chunk]
  const middle = Math.ceil(chunk.length / 2)
  return [...splitToDecodedBound(chunk.subarray(0, middle)), ...splitToDecodedBound(chunk.subarray(middle))]
}

function compressBoundedSlices(initialChunks) {
  const roots = initialChunks.flatMap(splitToDecodedBound)
  let pending = roots
  const compressedMap = new Map()
  while (pending.length > 0) {
    const compressedBatch = compressBatchSync(pending)
    const nextPending = []
    for (let i = 0; i < pending.length; i++) {
      const chunk = pending[i]
      const compressed = compressedBatch[i]
      if (compressed.length <= MAX_COMPRESSED_STREAM) {
        compressedMap.set(chunk, compressed)
      } else {
        const middle = Math.ceil(chunk.length / 2)
        const left = chunk.subarray(0, middle)
        const right = chunk.subarray(middle)
        compressedMap.set(chunk, [left, right])
        nextPending.push(left, right)
      }
    }
    pending = nextPending
  }
  const collect = chunk => {
    const entry = compressedMap.get(chunk)
    if (Array.isArray(entry)) return [...collect(entry[0]), ...collect(entry[1])]
    return [{ chunk, compressed: entry }]
  }
  return roots.flatMap(collect)
}

// A flagged compressed length includes a 12-byte, little-endian
// operand directory. Expanded sizes and every existing limit stay fixed.
function filterCode(streams, wasm, codeEnd) {
  const selected = streams.filter(
    ({ chunk }) => chunk.byteOffset - wasm.byteOffset < codeEnd && chunk.length >= PARALLEL_BYTE_THRESHOLD,
  )
  const parts = selected.map(({ chunk }) => separateOperands(chunk))
  const packed = compressBatchSync(parts.map(p => p.bytes))
  for (const [i, stream] of selected.entries()) {
    const { header } = parts[i]
    const compressed = packed[i]
    if (compressed.length + header.length >= stream.compressed.length) continue
    const result = Buffer.alloc(stream.chunk.length)
    restoreOperands(brotliDecompressSync(compressed, { maxOutputLength: result.length }), header, result)
    if (!result.equals(stream.chunk)) throw new Error('WASM operand filter changed module bytes')
    stream.filtered = true
    stream.compressed = Buffer.concat([header, compressed])
  }
}

// Separate packing from compilation so an existing optimized artifact can be
// repackaged without changing its byte identity or re-running wasm-opt.
export function packGeometryKernel(wasm, output, publicWasm) {
  const stampPath = resolve(output, '.wasm-pack-stamp-brotli24-16-font-sections-v1-sept118-v1-bounded-streams20-v2')
  const packOutputs = [
    resolve(output, 'kernel_bg.wasm'),
    resolve(publicWasm, 'geometry-kernel.wasm'),
    resolve(output, 'identity.ts'),
    resolve(output, 'bytes.ts'),
  ]
  if (packStampHit(stampPath, wasm, packOutputs)) {
    console.log('geometry-kernels: wasm unchanged, skipping packaging (stamp hit)')
    return
  }
  if (wasm.length > 20 * 1024 * 1024) throw new Error('Geometry WASM exceeds decompression output limit')
  const identity = wasmArtifactIdentityModule(wasm, 20 * 1024 * 1024)
  const module = new WebAssembly.Module(wasm)
  if (WebAssembly.Module.imports(module).length) throw new Error('Geometry WASM must not import external functions')
  // Separate code from following data without changing decoded WASM identity.
  let at = 8
  let split = wasm.length
  while (at < wasm.length) {
    const id = wasm[at++]
    let length = 0
    let shift = 0
    let byte
    do {
      if (at >= wasm.length || shift > 28) throw new Error('Invalid WASM section length')
      byte = wasm[at++]
      length += (byte & 127) * 2 ** shift
      shift += 7
    } while (byte & 128)
    at += length
    if (at > wasm.length) throw new Error('Truncated WASM section')
    if (id === 10) split = at
  }
  const chunks = split < wasm.length ? [wasm.subarray(0, split), wasm.subarray(split)] : [wasm]
  const streams = compressBoundedSlices(chunks)
  if (streams.length > 8) throw new Error('Geometry WASM requires too many compressed streams')
  const inputSize = streams.reduce((n, s) => n + 8 + s.compressed.length, 1)
  if (inputSize > 8 * 1024 * 1024) filterCode(streams, wasm, split)
  const header = Buffer.alloc(5 + 8 * streams.length)
  header.writeUInt32LE(wasm.length + 0x80000000)
  header[4] = streams.length
  streams.forEach(({ chunk, compressed }, i) => {
    header.writeUInt32LE(chunk.length, 5 + 8 * i)
    header.writeUInt32LE(compressed.length + (streams[i].filtered ? 0x80000000 : 0), 9 + 8 * i)
  })
  const packed = Buffer.concat([header, ...streams.map(stream => stream.compressed)])
  if (packed.length - 4 > 8 * 1024 * 1024) throw new Error('Geometry WASM exceeds compressed input limit')
  const bytes = encodeSeptBase118(packed)
  writeFileSync(resolve(output, 'kernel_bg.wasm'), wasm)
  writeFileSync(resolve(publicWasm, 'geometry-kernel.wasm'), wasm)
  writeFileSync(
    resolve(output, 'bytes.ts'),
    `// Generated by build-geometry-kernels.mjs; do not edit.\nexport default '${bytes}'\n`,
  )
  writeFileSync(resolve(output, 'identity.ts'), identity)
  writePackStamp(stampPath, wasm, packOutputs)
}
