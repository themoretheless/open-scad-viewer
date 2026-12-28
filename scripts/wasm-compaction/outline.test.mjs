// Run with node --test scripts/wasm-compaction/outline.test.mjs.
import assert from 'node:assert/strict'
import { test } from 'node:test'
import binaryen from 'binaryen'
import { outlineWasm } from './outline.mjs'

function moduleWithRepeats() {
  const blocks = Array.from({ length: 36 }, (_, n) => {
    const x = n % 2 ? 1 : 0
    const y = 1 - x
    return `(local.set 0
      (i32.add
        (i32.xor (local.get ${x}) (i32.const ${n}))
        (i32.wrap_i64 (i64.rotl (i64.xor (local.get 2)
          (i64.extend_i32_u (local.get ${y}))) (i64.const 41)))))
      (global.set $g (i32.add (global.get $g) (local.get 0)))
      (i32.store (i32.const 16) (i32.xor (global.get $g) (local.get ${y})))
      (local.set 3 (f64.add (local.get 3)
        (f64.mul (f64.convert_i32_s (i32.load (i32.const 16))) (f64.const 0.25))))`
  })
  const source = `(module
    (memory (export "mem") 1 1)
    (global $g (export "counter") (mut i32) (i32.const 0))
    (func (export "step") (param i32 i32 i64 f64) (result f64)
      ${blocks.join('\n')}
      (if (i32.eqz (local.get 1)) (then (unreachable)))
      (local.get 3)))`
  const module = binaryen.parseText(source)
  try {
    module.setFeatures(module.getFeatures() | binaryen.Features.MutableGlobals)
    assert(module.validate())
    return module.emitBinary()
  } finally {
    module.dispose()
  }
}

test('outlining preserves typed results, global and memory writes, local mutation and traps', () => {
  const input = moduleWithRepeats()
  assert.equal(outlineWasm(input, input.byteLength), input)
  const smaller = outlineWasm(input, 0)
  assert(smaller.byteLength < input.byteLength)
  assert.deepEqual(smaller, outlineWasm(input, 0))
  const [before, after] = [input, smaller].map(bytes => new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports)
  for (let i = -75; i < 76; i++) {
    const args = [17 * i, i, (BigInt(i) << 58n) - 1n, Math.sin(i)]
    if (!i) {
      for (const module of [before, after]) assert.throws(() => module.step(...args), WebAssembly.RuntimeError)
    } else {
      assert.equal(after.step(...args), before.step(...args))
    }
    assert.equal(after.counter.value, before.counter.value)
    assert.deepEqual(new Uint8Array(after.mem.buffer), new Uint8Array(before.mem.buffer))
  }
})

test('a shared call returns one value, and the others stay on the stack in their order', () => {
  // Each call is a barrier. The four computed arguments are the complete eligible sequence
  // between calls. Several results of a function travel over the stack on x64, where a
  // pointer trapped in Node 20, so a leaf may take only a part that leaves one value.
  const site = `(call $mix
    (i32.xor (i32.mul (local.get 0) (i32.const 77777)) (i32.const -32100))
    (i64.rotl (i64.xor (local.get 1) (i64.const 123456789)) (i64.const 30))
    (f32.abs (local.get 2))
    (f64.add (local.get 3) (f64.const 1.25)))`
  const module = binaryen.parseText(`(module
    (global $v (mut f64) (f64.const 0))
    (func $mix (param i32 i64 f32 f64)
      (global.set $v (f64.add (global.get $v)
        (f64.sub
          (f64.add (f64.convert_i32_s (local.get 0)) (f64.convert_i64_s (local.get 1)))
          (f64.mul (f64.promote_f32 (local.get 2)) (local.get 3))))))
    (func (export "accumulate") (param i32 i64 f32 f64) (result f64)
      ${site.repeat(30)}
      (global.get $v)))`)
  try {
    assert(module.validate())
    const input = module.emitBinary()
    const output = outlineWasm(input, 0)
    const decoded = binaryen.readBinary(output)
    try {
      const resultTypes = Array.from({ length: decoded.getNumFunctions() }, (_, i) =>
        binaryen.expandType(binaryen.getFunctionInfo(decoded.getFunctionByIndex(i)).results),
      )
      assert(output.byteLength < input.byteLength)
      assert(resultTypes.length > 2)
      assert(resultTypes.every(t => t.length <= 1))
    } finally {
      decoded.dispose()
    }
    const [before, after] = [input, output].map(
      bytes => new WebAssembly.Instance(new WebAssembly.Module(bytes)).exports,
    )
    for (let i = -25; i <= 25; i++) {
      const args = [i, BigInt(i) << 39n, i * 0.25, Math.sin(i)]
      assert.equal(after.accumulate(...args), before.accumulate(...args))
    }
  } finally {
    module.dispose()
  }
})
