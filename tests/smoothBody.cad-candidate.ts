import { beforeAll, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { createBrepBox, tessellateNurbsBrep, analyzeNurbsBrep } from '../src/kernel/geometry/brep/core'
import { smoothBody, validSmoothBody } from '../src/kernel/smoothBody'
import { parseOpenSCAD } from '../src/language/openscadParser'

beforeAll(async () => {
  await warmGeometryKernel()
})
const box = () => tessellateNurbsBrep(createBrepBox([-10, -10, -10], [10, 10, 10]), 4)
const make = (sharpDegrees: number) => smoothBody({ mesh: box(), sharpDegrees, maxDeviationMm: 0.001 })

it('makes six smooth faces of a box, and the box itself with all edges sharp', () => {
  const round = make(180)
  expect(validSmoothBody(round)).toBe(true)
  expect([round.brep.faces.length, round.brep.bodies.length, round.sharpEdges]).toEqual([6, 1, 0])
  expect(round.accuracy.distanceMm).toBeLessThan(0.001)
  expect(analyzeNurbsBrep(round.brep).signedVolumeMm3).toBeCloseTo(2620.4, 0)
  const same = make(30)
  expect(same.sharpEdges).toBe(12)
  expect(analyzeNurbsBrep(same.brep).signedVolumeMm3).toBeCloseTo(8000, 6)
})

it('refuses a mesh that is not closed', () => {
  const { positions, indices } = box()
  const open = { positions, indices: indices.slice(0, -6) }
  expect(() => smoothBody({ mesh: open, sharpDegrees: 180, maxDeviationMm: 0.01 })).toThrow('SMOOTH_BODY_OPEN')
})

const cage =
  'subdivision_cage([[0,0,0],[10,0,0],[0,10,0],[10,10,0],[0,0,10],[10,0,10],[0,10,10],[10,10,10]],[[0,2,3,1],[4,5,7,6],[0,1,5,4],[2,6,7,3],[0,4,6,2],[1,3,7,5]])'
// The middle of a cube's face: (16 + 4 * 4 * 3/4 + 4 * 5/9) / 36 of its height.
const LIMIT = (10 * (16 + 12 + 20 / 9)) / 36
it.each([
  ['a cage', cage, '', LIMIT],
  ['a cage with sharp edges', cage, '0.01mm,30deg', 10],
  ['a mesh', 'brep_box([0mm,0mm,0mm],[10mm,10mm,10mm]).brep_tessellate(2)', '0.01mm', LIMIT],
] as const)('gives a body for Rush text from %s', async (_name, source, args, expected) => {
  const scene = await parseOpenSCAD(`// @rush/1\nshow ${source}.subdivision_to_brep(${args}).brep_tessellate(8)`)
  const z = scene.meshes[0]!.vertices.filter((_, i) => i % 6 === 2)
  const height = Math.max(...z) - Math.min(...z)
  // Mesh vertices are single precision.
  expect(height).toBeCloseTo(expected, 5)
})
