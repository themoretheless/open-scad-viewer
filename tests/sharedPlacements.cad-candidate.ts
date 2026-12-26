import { beforeAll, expect, it } from 'vitest'
import { callGeometryRust, warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { createBrepBox, createBrepCylinder, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { expandPlacements, type SharedPlacements } from '../src/kernel/sharedPlacements'

beforeAll(warmGeometryKernel)

const move = (x: number, y: number, z: number) => [
  [1, 0, 0, x],
  [0, 1, 0, y],
  [0, 0, 1, z],
  [0, 0, 0, 1],
]
const turned = [
  [0, -1, 0, 3],
  [1, 0, 0, -2],
  [0, 0, 1, 7.25],
  [0, 0, 0, 1],
]
const mirrored = [
  [-1, 0, 0, 0],
  [0, 1, 0, 0],
  [0, 0, 1, 0],
  [0, 0, 0, 1],
]
const plain = (value: unknown) =>
  JSON.parse(JSON.stringify(value, (_, v) => (ArrayBuffer.isView(v) ? Array.from(v as Float64Array) : v)))

it.each([
  ['box', () => createBrepBox([0, 0, 0], [10, 20, 30])],
  ['cylinder', () => createBrepCylinder(3, 8)],
])('answers placements of a %s exactly as separate transforms', (_, create) => {
  const brep = create()
  const body = { mesh: tessellateNurbsBrep(brep, 8), brep }
  const spread = Array.from({ length: 70 }, (_, i) => move(i * 1.1, -i / 3, 0))
  for (const matrices of [
    [...spread, turned, mirrored, move(0, 0, 0)],
    [mirrored, turned],
    [turned],
    [turned, turned],
  ]) {
    const separate = callGeometryRust<object[]>('cad_instances', { ...body, matrices })
    const answer = callGeometryRust<SharedPlacements<object>>('cad_instances', { ...body, matrices, shared: true })
    const together = expandPlacements(answer)
    expect(plain(together)).toEqual(plain(separate))
    expect(JSON.stringify(plain(answer)).length).toBeLessThan(JSON.stringify(plain(separate)).length + 20_000)
    expect(new Set(together).size).toBe(matrices.length)
  }
})
