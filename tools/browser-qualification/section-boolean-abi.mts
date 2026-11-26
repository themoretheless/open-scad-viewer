// Run with Node TypeScript support, a geometry WASM path and the native inspect-request executable.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { encodeBinary, decodeBinary } from '../../src/core/valueBinaryCodec.ts'

const [wasm, native] = process.argv.slice(2)
const fixture = (name: string) => JSON.parse(readFileSync(new URL(
  '../../crates/brep-core/tests/fixtures/rational-stock-rim/' + name + '.json', import.meta.url), 'utf8'))
const source = fixture('source'), target = fixture('stock')
const {instance} = await WebAssembly.instantiate(readFileSync(wasm), {})
const w = instance.exports as unknown as {
  memory: WebAssembly.Memory
  abi_alloc(n: number): number
  abi_free(p: number,n: number): void
  abi_request(op: number,p: number,n: number): bigint
}
let swappedDifference: {parts: unknown, bounds: unknown} | undefined
for (const [operation, cavities, swapped] of [
  ['union', [[2]]], ['intersection', [[0,0,0]]], ['difference', [[0,0]]],
  ['difference', [[0]], true], ['reverseDifference', [[0]]], ['xor', [[0,0],[0]]],
] as const) {
  const input = {op:'brep_sew_section_boolean', operation, source:swapped ? target : source, target:swapped ? source : target, ...(operation === 'difference' && !swapped ? {targetFace:1} : {}), toleranceUv:1e-8}
  const expected = JSON.parse(execFileSync(native, {input:JSON.stringify(input),encoding:'utf8',maxBuffer:32<<20}))
  assert.equal(expected.ok,true,JSON.stringify(expected.error))
  const bytes = encodeBinary(input), ptr = w.abi_alloc(bytes.length)
  try {
    new Uint8Array(w.memory.buffer,ptr,bytes.length).set(bytes)
    const packed = w.abi_request(0,ptr,bytes.length), p = Number(packed & 0xffffffffn), n = Number(packed >> 32n)
    try {
      const reply = JSON.parse(JSON.stringify(decodeBinary(new Uint8Array(w.memory.buffer,p,n))))
      assert.deepEqual(reply,expected)
      assert.deepEqual(reply.value.sourceRequest,input)
      assert.equal(reply.value.targetFace,1)
      assert.deepEqual(reply.value.partitionOperandOrder,swapped ? ["target","source"] : ["source","target"])
      assert.deepEqual(reply.value.parts.map((part: {bodies: {innerShells:number[]}[]}) =>
        part.bodies.map(body => body.innerShells.length)),cavities)
      const material = {parts:reply.value.parts, bounds:reply.value.operandMaterialVolumeBoundsMm3}
      if (swapped) swappedDifference = material
      if (operation === 'reverseDifference') assert.deepEqual(material, swappedDifference)
      console.log(operation, swapped ? 'swapped operands' : 'original operands', 'native/WASM match')
    } finally { w.abi_free(p,n) }
  } finally { w.abi_free(ptr,bytes.length) }
}
