import { expect, it } from 'vitest'
import {
  DirectHistory,
  emptyDirectDocument,
  parseDirectDocument,
  serializeDirectDocument,
} from '../src/app/directModeling'
import {
  omitLivePatternCopy,
  pathPatternArcLength,
  pathPatternStepMm,
  restoreLivePatternCopy,
  setLiveBodyPattern,
  type LiveBodyPattern,
} from '../src/app/liveBodyPattern'
import { createBrepBox, tessellateNurbsBrep } from '../src/kernel/geometry/brep'
import { resolveSolidInstances } from '../src/kernel/solidInstances'

function seedAt(x: number, half = 1) {
  const brep = createBrepBox([x - half, -half, 0], [x + half, half, 2])
  return { id: 'source', name: 'Pin', brep, mesh: tessellateNurbsBrep(brep, 1) }
}

function applyMatrix(m: number[][], p: [number, number, number]): [number, number, number] {
  return [
    m[0]![0]! * p[0] + m[0]![1]! * p[1] + m[0]![2]! * p[2] + m[0]![3]!,
    m[1]![0]! * p[0] + m[1]![1]! * p[1] + m[1]![2]! * p[2] + m[1]![3]!,
    m[2]![0]! * p[0] + m[2]![1]! * p[1] + m[2]![2]! * p[2] + m[2]![3]!,
  ]
}

it('spaces 8 tangent copies around R20 circle with step 5π, propagates edits, resizes path and supports omit/undo', () => {
  const seed = { ...emptyDirectDocument(), bodies: [seedAt(20)] }
  const circlePattern: LiveBodyPattern = {
    kind: 'path',
    path: { kind: 'circle', center: [0, 0, 0], normal: [0, 0, 1], radius: 20 },
    count: 8,
    orientation: 'tangent',
  }
  expect(pathPatternArcLength(circlePattern.path)).toBeCloseTo(40 * Math.PI, 9)
  expect(pathPatternStepMm(circlePattern)).toBeCloseTo(5 * Math.PI, 9)

  const history = new DirectHistory(seed)
  history.commit(setLiveBodyPattern(history.document, 'source', circlePattern))
  let doc = resolveSolidInstances(history.document)

  expect(doc.bodies).toHaveLength(8)
  const copyIds = doc.bodies.filter(b => b.instance?.pattern).map(b => b.id)
  expect(copyIds).toEqual([
    'source:pattern:1',
    'source:pattern:2',
    'source:pattern:3',
    'source:pattern:4',
    'source:pattern:5',
    'source:pattern:6',
    'source:pattern:7',
  ])

  // Start point [20, 0, 0] is occupied only by the source.
  for (const copy of doc.bodies.filter(b => b.instance?.pattern)) {
    const pos = applyMatrix(copy.instance!.matrix, [20, 0, 0])
    expect(Math.hypot(pos[0] - 20, pos[1], pos[2])).toBeGreaterThan(10)
  }

  const copy2 = doc.bodies.find(b => b.id === 'source:pattern:2')!
  const copy2Pos = applyMatrix(copy2.instance!.matrix, [20, 0, 0])
  expect(copy2Pos[0]).toBeCloseTo(0, 6)
  expect(copy2Pos[1]).toBeCloseTo(20, 6)
  expect(copy2Pos[2]).toBeCloseTo(0, 6)
  // Tangent orientation rotates local +X onto +Y at 90°.
  expect(copy2.instance!.matrix[0]![0]).toBeCloseTo(0, 6)
  expect(copy2.instance!.matrix[1]![0]).toBeCloseTo(1, 6)

  const copy4Pos = applyMatrix(doc.bodies.find(b => b.id === 'source:pattern:4')!.instance!.matrix, [20, 0, 0])
  expect(copy4Pos[0]).toBeCloseTo(-20, 6)
  expect(copy4Pos[1]).toBeCloseTo(0, 6)
  const copy6Pos = applyMatrix(doc.bodies.find(b => b.id === 'source:pattern:6')!.instance!.matrix, [20, 0, 0])
  expect(copy6Pos[0]).toBeCloseTo(0, 6)
  expect(copy6Pos[1]).toBeCloseTo(-20, 6)

  // Editing the source propagates to all 7 copies on resolve.
  const resizedSource = seedAt(20, 2)
  doc = resolveSolidInstances({
    ...doc,
    bodies: doc.bodies.map(b => (b.id === 'source' ? { ...resizedSource, livePattern: b.livePattern } : b)),
  })
  expect(doc.bodies.find(b => b.id === 'source:pattern:2')!.mesh.positions.length).toBe(
    resizedSource.mesh.positions.length,
  )

  // Changing circle radius updates step length and copy positions.
  const biggerCircle: LiveBodyPattern = {
    kind: 'path',
    path: { kind: 'circle', center: [0, 0, 0], normal: [0, 0, 1], radius: 30 },
    count: 8,
    orientation: 'tangent',
  }
  expect(pathPatternStepMm(biggerCircle)).toBeCloseTo(7.5 * Math.PI, 9)
  const biggerDoc = resolveSolidInstances(
    setLiveBodyPattern({ ...emptyDirectDocument(), bodies: [seedAt(30)] }, 'source', biggerCircle),
  )
  const biggerCopy2Pos = applyMatrix(
    biggerDoc.bodies.find(b => b.id === 'source:pattern:2')!.instance!.matrix,
    [30, 0, 0],
  )
  expect(biggerCopy2Pos[0]).toBeCloseTo(0, 6)
  expect(biggerCopy2Pos[1]).toBeCloseTo(30, 6)

  // Delete copy #3 without renumbering #4..#7, then undo via DirectHistory and restoreLivePatternCopy.
  history.commit(omitLivePatternCopy(resolveSolidInstances(history.document), 'source:pattern:3'))
  const afterOmit = resolveSolidInstances(history.document)
  expect(afterOmit.bodies).toHaveLength(7)
  expect(afterOmit.bodies.find(b => b.id === 'source:pattern:3')).toBeUndefined()
  expect(afterOmit.bodies.find(b => b.id === 'source:pattern:4')).toBeDefined()
  expect(afterOmit.bodies.find(b => b.id === 'source:pattern:7')).toBeDefined()
  const copy4AfterOmit = applyMatrix(
    afterOmit.bodies.find(b => b.id === 'source:pattern:4')!.instance!.matrix,
    [20, 0, 0],
  )
  expect(copy4AfterOmit[0]).toBeCloseTo(-20, 6)

  const restoredDirect = restoreLivePatternCopy(afterOmit, 'source', 3)
  expect(restoredDirect.bodies).toHaveLength(8)
  expect(restoredDirect.bodies.find(b => b.id === 'source:pattern:3')).toBeDefined()

  history.undo()
  const afterUndo = resolveSolidInstances(history.document)
  expect(afterUndo.bodies).toHaveLength(8)
  expect(afterUndo.bodies.find(b => b.id === 'source:pattern:3')).toBeDefined()
})

it('updates open polyline path copy spacing when path length changes and validates bad inputs', () => {
  const seed = { ...emptyDirectDocument(), bodies: [seedAt(0)] }
  const poly20: LiveBodyPattern = {
    kind: 'path',
    path: {
      kind: 'polyline',
      points: [
        [0, 0, 0],
        [20, 0, 0],
      ],
    },
    count: 4,
    orientation: 'fixed',
  }
  expect(pathPatternStepMm(poly20)).toBeCloseTo(20 / 3, 9)
  const doc20 = resolveSolidInstances(setLiveBodyPattern(seed, 'source', poly20))
  expect(doc20.bodies).toHaveLength(4)
  expect(doc20.bodies.find(b => b.id === 'source:pattern:3')!.instance!.matrix[0]![3]).toBeCloseTo(20, 6)

  const poly30: LiveBodyPattern = {
    kind: 'path',
    path: {
      kind: 'polyline',
      points: [
        [0, 0, 0],
        [30, 0, 0],
      ],
    },
    count: 4,
    orientation: 'fixed',
  }
  expect(pathPatternStepMm(poly30)).toBeCloseTo(10, 9)
  const doc30 = resolveSolidInstances(setLiveBodyPattern(seed, 'source', poly30))
  expect(doc30.bodies.find(b => b.id === 'source:pattern:1')!.instance!.matrix[0]![3]).toBeCloseTo(10, 6)
  expect(doc30.bodies.find(b => b.id === 'source:pattern:2')!.instance!.matrix[0]![3]).toBeCloseTo(20, 6)
  expect(doc30.bodies.find(b => b.id === 'source:pattern:3')!.instance!.matrix[0]![3]).toBeCloseTo(30, 6)

  expect(() =>
    setLiveBodyPattern(seed, 'source', {
      kind: 'path',
      path: { kind: 'circle', center: [0, 0, 0], normal: [0, 0, 1], radius: -5 },
      count: 4,
    }),
  ).toThrow(expect.objectContaining({ code: 'DIRECT_PATTERN_ARRAY' }))

  // parseDirectDocument rejects invalid persisted livePattern values (I-02).
  const badRadius = JSON.parse(serializeDirectDocument(seed))
  badRadius.bodies[0].livePattern = {
    kind: 'path',
    path: { kind: 'circle', center: [0, 0, 0], normal: [0, 0, 1], radius: -5 },
    count: 4,
  }
  expect(() => parseDirectDocument(JSON.stringify(badRadius))).toThrow(/radius/i)

  const badCount = JSON.parse(serializeDirectDocument(seed))
  badCount.bodies[0].livePattern = {
    kind: 'path',
    path: { kind: 'circle', center: [0, 0, 0], normal: [0, 0, 1], radius: 10 },
    count: 300,
  }
  expect(() => parseDirectDocument(JSON.stringify(badCount))).toThrow(/2–256/)

  const onInstance = JSON.parse(serializeDirectDocument(seed))
  onInstance.bodies[0].instance = {
    sourceId: 'other',
    matrix: [
      [1, 0, 0, 0],
      [0, 1, 0, 0],
      [0, 0, 1, 0],
      [0, 0, 0, 1],
    ],
  }
  onInstance.bodies[0].livePattern = poly20
  expect(() => parseDirectDocument(JSON.stringify(onInstance))).toThrow(/independent source body/i)
})
