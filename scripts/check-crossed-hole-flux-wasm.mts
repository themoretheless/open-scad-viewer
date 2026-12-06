import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { createHash } from 'node:crypto'
import { resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { verifyPackedWasmChunk } from './verify-packed-wasm.mjs'
import { encodeBinary, decodeBinary } from '../src/core/valueBinaryCodec.ts'

const [wasmPath, inputPath, mode] = process.argv.slice(2)
assert(mode === undefined || mode === '--discover')
const request = JSON.parse(readFileSync(inputPath, 'utf8'))
if (mode === '--discover') {
  delete request.charts
  request.measureShell = 0
  delete request.seedUv
}
const fixture = 'crossed-hole-flux'
const binary = readFileSync(wasmPath)
const binarySha256 = createHash('sha256').update(binary).digest('hex')
if (resolve(wasmPath) === fileURLToPath(new URL('../public/wasm/geometry-kernel.wasm', import.meta.url))) {
  const packed = readFileSync(new URL('../src/generated/geometry-kernels/bytes.ts', import.meta.url), 'utf8')
  verifyPackedWasmChunk(packed, binary, fixture)
  const { default: identity } = await import('../src/generated/geometry-kernels/identity.ts')
  assert.equal(identity.sha256, binarySha256)
  assert.equal(identity.byteLength, binary.length)
}
const module = await WebAssembly.compile(binary)
assert.deepEqual(WebAssembly.Module.imports(module), [])
const { exports } = await WebAssembly.instantiate(module, {})
const wasm = exports as unknown as {
  memory: WebAssembly.Memory
  abi_alloc(length: number): number
  abi_request(op: number, ptr: number, length: number): bigint
  abi_free(ptr: number, length: number): void
}
function call(payload: unknown) {
  const input = encodeBinary(payload)
  const ptr = wasm.abi_alloc(input.length)
  try {
    new Uint8Array(wasm.memory.buffer, ptr, input.length).set(input)
    const packed = wasm.abi_request(0, ptr, input.length)
    const start = Number(packed & 0xffffffffn),
      length = Number(packed >> 32n)
    assert(start && length)
    try {
      const reply = decodeBinary(new Uint8Array(wasm.memory.buffer, start, length)) as ReturnType<typeof JSON.parse>
      return reply
    } finally {
      wasm.abi_free(start, length)
    }
  } finally {
    wasm.abi_free(ptr, input.length)
  }
}
{
  const reply = call(request)
  assert(reply.ok, JSON.stringify(reply.error))
  const { insideFaces, faceCount, boundaryEdges, eulerCharacteristic } = reply.value
  assert.equal(insideFaces.length, 2)
  assert.notEqual(insideFaces[0].face, insideFaces[1].face)
  assert.equal(faceCount, request.model.faces.length + 2)
  assert.equal(boundaryEdges, 0)
  assert.equal(eulerCharacteristic, 0)
  const radius = 0.3125,
    offset = 0.1
  const segment = radius ** 2 * Math.acos(offset / radius) - offset * Math.sqrt(radius ** 2 - offset ** 2)
  for (const {
    signedFluxBounds: [lo, hi],
  } of insideFaces) {
    assert(lo > 0 && lo <= segment && segment <= hi)
  }
  if (mode === '--discover') {
    const [lo, hi] = reply.value.signedShellVolumeBounds
    assert(lo > 0 && lo <= 0.84 && 0.84 <= hi)
  }
  if (request.nextBoolean) {
    const result = reply.value.nextBoolean
    assert.equal(result.bodies, 1)
    assert.equal(result.cavities, 1)
    assert.equal(result.faces, faceCount + request.nextBoolean.model.faces.length)
    const [lo, hi] = result.volumeBounds
    const expected = 0.84 - 0.125 ** 3
    assert(lo <= expected && expected <= hi && hi - lo <= request.volumeError)
  }
  if (mode === '--discover' && request.nextBoolean) {
    const stations = [0, 0.125, 0.375, 0.625, 0.875, 1]
    const offsets = [0.0625, -0.0625, 0.0625, 0.0625, -0.0625, 0.0625]
    const opposingSurface = {
      degreeU: 2,
      degreeV: 2,
      knotsU: [0, 0, 0, 0.25, 0.5, 0.75, 1, 1, 1],
      knotsV: [0, 0, 0, 1, 1, 1],
      controlPoints: stations.map((x, i) => [0.25, -0.25, 0.25].map((q, j) => [x, j / 2, offsets[i] + q])),
      weights: stations.map(() => [1, 1, 1]),
      periodicU: false,
      periodicV: false,
    }
    const regions = call({
      op: 'brep_split_closed_ss_regions',
      model: request.model,
      face: request.face,
      toleranceUv: request.toleranceUv,
      opposingSurface,
    })
    assert(regions.ok, JSON.stringify(regions.error))
    assert.deepEqual(regions.value.branches, [0, 1])
    assert.equal(new Set(regions.value.regionFaces).size, 3)
    assert.equal(regions.value.faceCount, request.model.faces.length + 2)
    assert.equal(regions.value.boundaryEdges, 0)
    assert.deepEqual(regions.value.parents, [null, null])
  }
  const invalid = structuredClone(request)
  if (mode === '--discover') invalid.face = -1
  else invalid.charts[0].start = 2
  assert.equal(call(invalid).ok, false)
  console.log(
    JSON.stringify({
      fixture,
      binarySha256,
      segment,
      insideFaces,
      boundaryEdges,
      eulerCharacteristic,
      signedShellVolumeBounds: reply.value.signedShellVolumeBounds,
      nextBoolean: reply.value.nextBoolean,
    }),
  )
  process.exit(0)
}
