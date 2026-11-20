import assert from 'node:assert/strict'
import { readFileSync, writeFileSync } from 'node:fs'
import { isDeepStrictEqual } from 'node:util'
import { parseDirectDocument } from '../src/app/directModeling'
import { SolidDisplayQueue } from '../src/kernel/solidDisplayQueue'
import { SolidDisplayCache } from '../src/kernel/solidDisplayCache'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { prepareSolidDisplay } from '../src/kernel/solidDisplayPreparation'

const [fixture, output] = process.argv.slice(2)
await warmGeometryKernel()
const document = parseDirectDocument(readFileSync(fixture, 'utf8'))
let preparedBodies = 0
const queue = new SolidDisplayQueue({
  run: async job => { preparedBodies++; return prepareSolidDisplay(job.mesh, job.brep, job.segments) },
  runBatch: async job => { preparedBodies += job.items.length; return job.items.map(item => prepareSolidDisplay(item.mesh, item.brep, item.segments)) },
  cancel() {},
}, new SolidDisplayCache(), async () => {})
await queue.prepare(document.bodies)
const sources = new Map(document.bodies.filter(b => !b.instance).map(b => [b.id, b]))
const displays = new Map<string, ReturnType<typeof prepareSolidDisplay>>()
const failures: Record<string, number> = {}
let checked = 0, maxPositionDifference = 0, maxNormalAngleDegrees = 0, unmatchedZeroNormals = 0
for (const body of document.bodies) {
  if (!body.instance) continue
  const { sourceId, matrix } = body.instance
  assert(matrix.every((row, i) => row.every((v, j) => j === 3 && i < 3 || v === Number(i === j))))
  const source = sources.get(sourceId)!
  let reference = displays.get(sourceId)
  if (!reference) {
    reference = prepareSolidDisplay(source.mesh, source.brep)
    displays.set(sourceId, reference)
  }
  const actual = prepareSolidDisplay(body.mesh, body.brep)
  assert.deepEqual(queue.get(body), actual, body.name)
  const positions = reference.mesh.positions.map((v, i) => v + matrix[i % 3][3])
  assert.equal(actual.mesh.positions.length, positions.length)
  let error = 0
  for (let i = 0; i < positions.length; i++) error = Math.max(error, Math.abs(actual.mesh.positions[i] - positions[i]))
  assert(Number.isFinite(error))
  maxPositionDifference = Math.max(maxPositionDifference, error)
  assert.equal(actual.normals.length, reference.normals.length)
  for (let i = 0; i < actual.normals.length; i++) {
    const a = actual.normals[i], b = reference.normals[i]
    if (!Math.hypot(...a) || !Math.hypot(...b)) {
      if (Math.hypot(...a) !== Math.hypot(...b)) unmatchedZeroNormals++
      continue
    }
    const cross = Math.hypot(a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])
    const dot = a[0]*b[0]+a[1]*b[1]+a[2]*b[2]
    const angle = Math.atan2(cross, dot) * 180 / Math.PI
    assert(Number.isFinite(angle))
    maxNormalAngleDegrees = Math.max(maxNormalAngleDegrees, angle)
  }
  const checks = {
    positions: error === 0,
    indices: isDeepStrictEqual(actual.mesh.indices, reference.mesh.indices),
    uv: isDeepStrictEqual(actual.mesh.uv, reference.mesh.uv),
    normals: isDeepStrictEqual(actual.normals, reference.normals),
    picking: isDeepStrictEqual(actual.map, reference.map),
    shellVisibility: isDeepStrictEqual(actual.closed, reference.closed) && isDeepStrictEqual(actual.workClosed, reference.workClosed),
  }
  for (const [field, match] of Object.entries(checks)) if (!match) failures[field] = (failures[field] ?? 0) + 1
  checked++
}
assert(checked > 0)
const result = {checked, preparedBodies, sources: displays.size, failures, maxPositionDifference, maxNormalAngleDegrees, unmatchedZeroNormals}
writeFileSync(output, JSON.stringify(result, null, 2) + '\n')
console.log(result)
if (Object.keys(failures).length) process.exitCode = 1
