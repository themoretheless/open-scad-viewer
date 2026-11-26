// Pass the release WASM and the JSON emitted by section_network_bridge_input.
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { encodeBinary, decodeBinary } from '../../src/core/valueBinaryCodec.ts'

const [wasmPath, fixturePath] = process.argv.slice(2)
const operands = JSON.parse(readFileSync(fixturePath, 'utf8'))
const { instance } = await WebAssembly.instantiate(readFileSync(wasmPath), {})
const wasm = instance.exports as unknown as {
  memory: WebAssembly.Memory
  abi_alloc(length: number): number
  abi_request(operation: number, pointer: number, length: number): bigint
  abi_free(pointer: number, length: number): void
}

for (const [operation, volume, bodies] of [
  ['intersection', '11/32', 1], ['difference', '21/32', 1], ['reverseDifference', '13/32', 1],
  ['union', '45/32', 1], ['xor', '17/16', 2],
] as const) {
  const request = { op: 'brep_sew_section_boolean', ...operands, operation, toleranceUv: 1e-8 }
  const bytes = encodeBinary(request)
  const input = wasm.abi_alloc(bytes.length)
  try {
    new Uint8Array(wasm.memory.buffer, input, bytes.length).set(bytes)
    const packed = wasm.abi_request(0, input, bytes.length)
    const output = Number(packed & 0xffffffffn), length = Number(packed >> 32n)
    try {
      const reply = JSON.parse(JSON.stringify(decodeBinary(new Uint8Array(wasm.memory.buffer, output, length))))
      assert.equal(reply.ok, true, JSON.stringify(reply.error))
      assert.equal(reply.value.representation, 'brep')
      assert.equal(reply.value.signedBoundaryVolumeMm3, volume)
      const model = reply.value.model
      assert.equal(model.bodies.length, bodies)
      const uses = model.edges.map(() => [0, 0])
      for (const shell of model.shells) {
        assert.equal(shell.closed, true)
        for (const faceUse of shell.faces) {
          const face = model.faces[faceUse.face]
          for (const wire of [face.outer, ...face.holes]) {
            for (const coedge of model.loops[wire].coedges) {
              uses[coedge.edge][Number(coedge.reversed !== faceUse.reversed)]++
            }
          }
        }
      }
      assert.ok(uses.length > 0)
      for (const edge of uses) assert.deepEqual(edge, [1, 1])
      console.log(operation, volume, bodies, 'closed')
    } finally { wasm.abi_free(output, length) }
  } finally { wasm.abi_free(input, bytes.length) }
}
