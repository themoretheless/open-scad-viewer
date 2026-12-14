// NODE_ENV=production node --import tsx benchmarks/mesh-binary-codec.mts /path/to/previous-codec.ts
import assert from 'node:assert/strict'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import * as candidate from '../src/core/valueBinaryCodec'

if (!process.argv[2]) throw new Error('Pass the baseline valueBinaryCodec.ts path')
const baseline: typeof candidate = await import(pathToFileURL(resolve(process.argv[2])).href)
const positions = Float64Array.from({ length: 90_000 }, (_, i) => (i % 5 ? Math.sin(i) * 10 : i - 40_000))
const indices = Uint32Array.from({ length: 180_000 }, (_, i) => i % 30_000)
const cpu = () => {
  const { user, system } = process.threadCpuUsage()
  return user + system
}

function compare(before: () => unknown, after: () => unknown) {
  const times = [[], []] as [number[], number[]]
  const methods = [before, after] as const
  for (let i = 0; i < 24; i++) {
    const outputs: unknown[] = []
    for (const k of i % 2 ? ([1, 0] as const) : ([0, 1] as const)) {
      const start = cpu()
      const value = methods[k]()
      const elapsed = cpu() - start
      if (i >= 7) times[k].push(elapsed)
      outputs[k] = value
    }
    assert.deepEqual(outputs[0], outputs[1])
  }
  return times.map(samples => samples.sort((a, b) => a - b)[8])
}

console.log(
  process.version,
  process.arch,
  'median thread CPU µs [baseline, candidate], 7 warmups, 17 alternating pairs',
)
for (const [name, input] of Object.entries({ positions, indices, mesh: { positions, indices } })) {
  const bytes = baseline.encodeBinary(input)
  const encode = compare(
    () => baseline.encodeBinary(input),
    () => candidate.encodeBinary(input),
  )
  const decode = compare(
    () => baseline.decodeBinary(bytes),
    () => candidate.decodeBinary(bytes),
  )
  console.log(name, { encode, decode })
}
