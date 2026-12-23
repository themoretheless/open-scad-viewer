import { expect, it } from 'vitest'
import { booleanMeshObjectsDetailed, createBoxMesh, createUvSphereMesh, transformMesh } from '../src/kernel/meshEditing'
import {
  checkMeshToolRequest,
  formatMeshToolNotice,
  middleAlong,
  type MeshToolName,
} from '../src/kernel/meshToolOptions'
import { runMeshTool } from '../src/kernel/meshTools'

const box = createBoxMesh([2, 2, 2])
const run = (tool: MeshToolName, value = 0, mesh = box, other?: typeof box) =>
  runMeshTool(mesh, { tool, value, axis: 'z' }, other)

it('measures a box without changing it', () => {
  const { meshes, facts } = run('inspect')
  expect(meshes).toEqual([])
  expect(facts).toMatchObject({ degenerate: 0, sharpEdges: 12, flatRegions: 6 })
  for (const side of [facts.boxX, facts.boxY, facts.boxZ]) expect(side).toBeCloseTo(2, 9)
  expect(run('section', 1).facts).toMatchObject({ contours: 1, holes: 0 })
  expect(run('section', 1).facts.area).toBeCloseTo(4, 9)
})

it('finds the hole of a hollow box in its section', () => {
  const hollow = run('shell', 0.25).meshes[0]!
  const { facts } = run('section', 1, hollow)
  expect(facts).toMatchObject({ contours: 2, holes: 1 })
  expect(facts.area).toBeCloseTo(4 - 1.5 ** 2, 9)
})

it('returns new shapes and leaves the source alone', () => {
  const before = structuredClone(box)
  const fine = run('refine', 2)
  const triangles = box.indices.length / 3
  expect(fine.facts).toEqual({ trianglesBefore: triangles, trianglesAfter: triangles * 16 })
  expect(run('decimate', 25, fine.meshes[0]).facts.trianglesAfter).toBeLessThanOrEqual(triangles * 4)
  expect(run('hull').meshes[0]!.indices.length).toBe(36)
  expect(run('cut', 1).meshes).toHaveLength(2)
  expect(run('compare', 0, box, transformMesh(box, [0, 0, 1], 0, 1)).facts.maxDistance).toBeCloseTo(1, 9)
  const grown = run('offset', 0.5).meshes[0]!
  expect(run('section', 1, grown).facts.area).toBeCloseTo(9, 9)
  expect(run('simplifyCoplanar').meshes).toHaveLength(1)
  expect(box).toEqual(before)
})

it('splits a box by another one and reports the volume balance', () => {
  const other = transformMesh(box, [1, 1, 1], 0, 1)
  const { meshes, facts } = run('split', 0, box, other)
  expect(meshes).toHaveLength(2)
  expect(facts.volume).toBeCloseTo(8, 9)
  expect(facts.outsideVolume! + facts.insideVolume!).toBeCloseTo(8, 9)
  expect(facts.volumeLoss).toBeCloseTo(0, 9)
  expect(() => run('split', 0, box, transformMesh(box, [9, 0, 0], 0, 1))).toThrow('does not cross')
  const open = { positions: other.positions, indices: other.indices.slice(0, -3) }
  expect(() => run('split', 0, box, open)).toThrow('strict mode')
})

it('refuses to repair a Boolean operand in strict mode', () => {
  const other = transformMesh(box, [1, 1, 1], 0, 1)
  const open = { positions: other.positions, indices: other.indices.slice(0, -3) }
  const { report } = booleanMeshObjectsDetailed(box, open, 'union')
  expect(report.operandRepaired).toEqual([false, true])
  expect(() => booleanMeshObjectsDetailed(box, open, 'union', undefined, { strict: true })).toThrow('operand 1')
  expect(booleanMeshObjectsDetailed(box, other, 'union', undefined, { strict: true }).report.isManifold).toBe(true)
})

it('outlines the shadow of a box', () => {
  const { meshes, facts } = run('projection')
  expect(meshes).toEqual([])
  expect(facts.contours).toBe(1)
  expect(facts.outlineArea).toBeCloseTo(4, 9)
})

it('welds a torn mesh, closes it and keeps its texture', () => {
  // Every triangle has its own corners, a hair apart, and one triangle is missing.
  const corners = Array.from(box.indices)
  const positions = corners.flatMap((v, i) => [0, 1, 2].map(k => box.positions[v * 3 + k]! + (i % 3) * 1e-4))
  const torn = {
    positions: Float64Array.from(positions).slice(9),
    indices: Uint32Array.from(corners.keys()).slice(0, -3),
  }
  const uv = Float64Array.from({ length: (torn.positions.length / 3) * 2 }, (_, i) => i)
  const loose = run('repair', 0, torn).facts
  const { meshes, facts } = run('repair', 0.001, { ...torn, uv })
  expect(facts).toMatchObject({ filledHoles: 1, refusedHoles: 0, trianglesAfter: corners.length / 3 })
  expect(facts.weldedVertices).toBeGreaterThan(loose.weldedVertices!)
  const mesh = meshes[0]!
  expect(mesh.uv).toHaveLength((mesh.positions.length / 3) * 2)
  expect(Array.from(mesh.uv!)).toContain(uv.at(-1))
  expect(run('inspect', 0, run('repair', 0.001, torn).meshes[0]).facts.flatRegions).toBe(6)
})

it('refuses what it cannot do', () => {
  expect(() => run('cut', 50)).toThrow('does not cross')
  expect(() => run('compare')).toThrow('second object')
  expect(() => checkMeshToolRequest({ tool: 'refine', value: 1.5, axis: 'z' })).toThrow('out of range')
  expect(() => checkMeshToolRequest({ tool: 'shell', value: Number.NaN, axis: 'z' })).toThrow('out of range')
  expect(() => checkMeshToolRequest({ tool: 'hull', value: 0, axis: 'z' })).not.toThrow()
})

it('starts a plane in the middle of the object', () => {
  expect(middleAlong(transformMesh(box, [0, 0, 5], 0, 1).positions, 'z')).toBe(6)
  expect(middleAlong([], 'x')).toBe(0)
})

it('reports the facts in the language of the interface', () => {
  expect(formatMeshToolNotice('section', { contours: 2, area: 1.75 }, 'ru')).toBe(
    'Сечение плоскостью. контуров: 2; площадь сечения, мм²: 1.75.',
  )
})

it('splits the sphere of the editor, which is closed and faces outward', () => {
  const sphere = createUvSphereMesh(10, 24, 16)
  expect(sphere.positions.length / 3).toBe(24 * 15 + 2)
  const { facts } = run('split', 0, sphere, transformMesh(createBoxMesh([20, 20, 20]), [0, 0, 0], 0, 1))
  expect(facts.volume).toBeGreaterThan(4000)
  expect(facts.volumeLoss).toBeCloseTo(0, 6)
})
