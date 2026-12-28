import { expect, it } from 'vitest'
import { emptyDirectDocument, type DirectDocument } from '../src/app/directModeling'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { createSolidInstance } from '../src/kernel/solidInstances'
import { liveBlenderSnapshot } from '../src/kernel/solidBlenderExchange'
import { planBlenderReturn } from '../src/kernel/blenderReturn'
import { applySolidSceneEdit } from '../src/kernel/solidSceneEdit'

const identity = [0, 1, 2, 3].map(i => [0, 1, 2, 3].map(j => +(i === j)))
const box = (values: ArrayLike<number>) =>
  [Math.min, Math.max].flatMap(pick =>
    [0, 1, 2].map(axis => pick(...Array.from(values).filter((_, i) => i % 3 === axis))),
  )

function scene(): DirectDocument {
  const document = { ...emptyDirectDocument(), blenderProjectId: 'p' }
  const brep = createBrepBox([0, 0, 0], [2, 3, 4])
  document.bodies.push({ id: 'exact', name: 'Exact', brep, mesh: tessellateNurbsBrep(brep, 1) })
  return createSolidInstance(
    document,
    'exact',
    'linked',
    identity.map((row, i) => (i === 0 ? [1, 0, 0, 10] : row)),
  )
}
const file = (bodies: object[], projectId = 'p') =>
  JSON.stringify({ schema: 'openscad-viewer/blender-return-1', units: 'mm', projectId, bodies })
const place = (document: DirectDocument, id: string, matrix: number[][]) => ({
  id,
  name: id,
  from: box(document.bodies.find(body => body.id === id)!.mesh.positions),
  place: matrix.map(row => row.map(Math.fround)),
})
function take(document: DirectDocument, bodies: object[]) {
  const { refused, ...returned } = planBlenderReturn(document, file(bodies))
  const options = { operation: 'blender-return' as const, id: '', ids: [], createdId: '', returned }
  const next = applySolidSceneEdit(document, { ...options, x: 0, y: 0, z: 0, axis: 'z', angle: 0, scale: 1 })
  const body = (id: string) => next.bodies.find(item => item.id === id)!
  return { refused, next, body, bounds: (id: string) => box(body(id).mesh.positions) }
}
const near = (actual: number[], expected: number[], digits = 5) =>
  expected.forEach((value, i) => expect(actual[i]).toBeCloseTo(value, digits))

it('moves and turns an exact body without losing its surfaces', () => {
  const document = scene()
  // A quarter turn about the origin, then a shift.
  const quarter = [
    [0, -1, 0, 20.1],
    [1, 0, 0, 0],
    [0, 0, 1, 5],
    [0, 0, 0, 1],
  ]
  const result = take(document, [place(document, 'exact', quarter)])
  expect(result.refused).toEqual([])
  expect(result.body('exact').brep).toBeDefined()
  near(result.bounds('exact'), [17.1, 0, 5, 20.1, 2, 9], 9)
  // The copy was not touched in Blender and stays where it was.
  near(result.bounds('linked'), [10, 0, 0, 12, 3, 4], 9)
})

it('follows any turn, half a turn as well, and a uniform scale', () => {
  const document = scene()
  for (const [axis, angle, scale] of [
    [[0.6, 0, 0.8], 37, 1],
    [[0.6, 0.8, 0], 180, 1],
    [[-1, 0, 0], 179.5, 2.5],
  ] as [number[], number, number][]) {
    const [x, y, z] = axis as [number, number, number]
    const [c, s] = [Math.cos((angle * Math.PI) / 180), Math.sin((angle * Math.PI) / 180)]
    const turn = [
      [c + x * x * (1 - c), x * y * (1 - c) - z * s, x * z * (1 - c) + y * s],
      [y * x * (1 - c) + z * s, c + y * y * (1 - c), y * z * (1 - c) - x * s],
      [z * x * (1 - c) - y * s, z * y * (1 - c) + x * s, c + z * z * (1 - c)],
    ].map(row => row.map(value => value * scale))
    const matrix = [...turn.map((row, i) => [...row, [7, -3, 11][i]!]), [0, 0, 0, 1]]
    const points = Array.from(document.bodies[0]!.mesh.positions)
    const expected = points.map((_, k) => {
      const p = points.slice(k - (k % 3), k - (k % 3) + 3)
      const row = matrix[k % 3]!
      return row[0]! * p[0]! + row[1]! * p[1]! + row[2]! * p[2]! + row[3]!
    })
    const result = take(document, [place(document, 'exact', matrix)])
    near(result.bounds('exact'), box(expected), 4)
    near(result.bounds('linked'), [10, 0, 0, 12, 3, 4], 4)
  }
})

it('moves a linked copy alone and together with its source', () => {
  const document = scene()
  const shift = (x: number) => identity.map((row, i) => (i === 0 ? [1, 0, 0, x] : row))
  const alone = take(document, [place(document, 'linked', shift(5))])
  near(alone.bounds('linked'), [15, 0, 0, 17, 3, 4], 9)
  expect(alone.body('linked').instance?.sourceId).toBe('exact')
  const both = take(document, [place(document, 'exact', shift(1)), place(document, 'linked', shift(5))])
  near(both.bounds('exact'), [1, 0, 0, 3, 3, 4], 9)
  near(both.bounds('linked'), [15, 0, 0, 17, 3, 4], 9)
})

it('adds meshes made in Blender and replaces only mesh bodies', () => {
  const mesh = { positions: [0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 1], indices: [0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3] }
  const first = take(scene(), [{ id: 'new', name: 'Handle', mesh, material: { name: 'Red', color: '#ff0000' } }])
  expect(first.body('new')).toMatchObject({ name: 'Handle', material: { color: '#ff0000' } })
  const positions = mesh.positions.map(value => value * 2)
  const second = take(first.next, [
    { id: 'new', name: 'Handle', mesh: { ...mesh, positions } },
    { id: 'exact', name: 'Exact', mesh },
  ])
  near(second.bounds('new'), [0, 0, 0, 2, 2, 2], 9)
  expect(second.refused).toEqual([{ name: 'Exact', reason: 'exact' }])
  expect(second.body('exact').brep).toBeDefined()
  const flags = JSON.parse(liveBlenderSnapshot(first.next, 'p').text).bodies
  expect(flags.map((body: { exact?: boolean }) => !!body.exact)).toEqual([true, true, false])
})

it('does not apply the same file twice, nor a file of another project', () => {
  const document = scene()
  const moved = place(
    document,
    'exact',
    identity.map((row, i) => (i === 0 ? [1, 0, 0, 5] : row)),
  )
  const { next } = take(document, [moved])
  expect(planBlenderReturn(next, file([moved, { ...moved, id: 'gone', name: 'gone' }]))).toMatchObject({
    moves: [],
    refused: [
      { name: 'exact', reason: 'changed' },
      { name: 'gone', reason: 'missing' },
    ],
  })
  expect(() => planBlenderReturn(document, file([moved], 'other'))).toThrow('another project')
  expect(() => planBlenderReturn(document, file([{ ...moved, place: [[1]] }]))).toThrow('damaged')
  expect(() => take(document, [place(document, 'exact', [[-1, 0, 0, 0], ...identity.slice(1)])])).toThrow('mirrors')
})
