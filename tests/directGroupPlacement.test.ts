import { expect, it } from 'vitest'
import { editDirectGroupParent, removeDirectGroup } from '../src/app/directGroupHierarchy'
import { moveGroupFrame, worldGroupPlacement } from '../src/app/directGroupPlacement'
import { parseDirectDocument, serializeDirectDocument, type DirectDocument } from '../src/app/directModeling'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { applySolidSceneEdit } from '../src/kernel/solidSceneEdit'

const shift = (x: number, y = 0, z = 0) => [
  [1, 0, 0, x],
  [0, 1, 0, y],
  [0, 0, 1, z],
  [0, 0, 0, 1],
]
const turn = [
  [0, -1, 0, 4],
  [1, 0, 0, 3],
  [0, 0, 1, 0],
  [0, 0, 0, 1],
]

it('composes a parent rotation with an existing child translation and preserves world placement on reparent and removal', () => {
  const groups = [
    { name: 'outer', source: '', matrix: shift(10) },
    { name: 'inner', source: '', parent: 'outer', matrix: shift(2) },
    { name: 'other', source: '', matrix: shift(-5) },
  ]
  const rotated = moveGroupFrame(groups, 'outer', turn)
  const expected = [
    [0, -1, 0, 4],
    [1, 0, 0, 15],
    [0, 0, 1, 0],
    [0, 0, 0, 1],
  ]
  expect(worldGroupPlacement(rotated, 'inner')).toEqual(expected)
  expect(worldGroupPlacement(editDirectGroupParent(rotated, 'inner', 'other'), 'inner')).toEqual(expected)
  expect(worldGroupPlacement(removeDirectGroup(rotated, 'outer'), 'inner')).toEqual(expected)
  expect(worldGroupPlacement(groups, 'inner')).toEqual(shift(12))
})

it('persists the same native pivot and scale as the transformed geometry', async () => {
  await warmGeometryKernel()
  const brep = createBrepBox([0, 0, 0], [2, 4, 6])
  const doc: DirectDocument = {
    version: 1,
    sketches: [],
    groups: [
      { name: 'child', source: '', parent: 'parent' },
      { name: 'parent', source: '' },
    ],
    bodies: [{ id: 'box', name: 'Box', group: 'child', brep, mesh: tessellateNurbsBrep(brep, 1) }],
  }
  const result = applySolidSceneEdit(doc, {
    operation: 'group-transform',
    group: 'parent',
    id: 'box',
    ids: ['box'],
    createdId: '',
    x: 3,
    y: 4,
    z: 5,
    angle: 90,
    scale: 2,
    axis: 'z',
  })
  const back = parseDirectDocument(serializeDirectDocument(result))
  const matrix = worldGroupPlacement(back.groups!, 'child')
  const expected = [
    [0, -2, 0, 8],
    [2, 0, 0, 4],
    [0, 0, 2, 2],
    [0, 0, 0, 1],
  ]
  expected.forEach((row, i) => row.forEach((value, j) => expect(matrix[i]![j]).toBeCloseTo(value, 10)))
  const points = back.bodies[0]!.brep!.vertices.map(vertex => vertex.point)
  for (const [axis, low, high] of [
    [0, 0, 8],
    [1, 4, 8],
    [2, 2, 14],
  ]) {
    expect(Math.min(...points.map(p => p[axis!]!))).toBeCloseTo(low!, 10)
    expect(Math.max(...points.map(p => p[axis!]!))).toBeCloseTo(high!, 10)
  }
  expect(doc.groups![1]!.matrix).toBeUndefined()
  back.groups![1]!.matrix = shift(Infinity)
  expect(() => parseDirectDocument(serializeDirectDocument(back))).toThrow(/placement/)
})
