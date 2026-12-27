import { describe, expect, it } from 'vitest'
import {
  resolveModelingSnap,
  sketchSnapGeometry,
  snapView,
  type SnapGeometry,
  type SnapOptions,
} from '../src/app/modelingSnaps'
import { convertGridSize, validGridStep } from '../src/app/modelingGrid'
import type { Vec3 } from '../src/app/directSketchGeometry'
import type { NurbsCurve } from '../src/kernel/nurbsCurve'
const targets = (parts: Partial<SnapGeometry> = {}): SnapGeometry => ({
  points: [],
  lines: [],
  curves: [],
  arcs: [],
  ...parts,
})
const seen = (pixels: number) => snapView(p => [p[0] * pixels, p[1] * pixels])
const front = snapView(p => [p[0] * 10, p[2] * 10])
const options: SnapOptions = { view: seen(10), grid: 0, geometry: true }
const caught = (point: Vec3, geometry: SnapGeometry, more: Partial<SnapOptions> = {}) =>
  resolveModelingSnap(point, [{ geometry }], { ...options, ...more })
const close = (actual: Vec3, expected: Vec3) => actual.forEach((v, i) => expect(v).toBeCloseTo(expected[i]!, 9))
describe('modeling snap targets', () => {
  it('uses a ten pixel capture radius at different zoom levels', () => {
    const geometry = targets({ points: [{ point: [10, 10, 0], kind: 'vertex' }] })
    expect(caught([10.9, 10, 0], geometry).kind).toBe('vertex')
    expect(caught([11.1, 10, 0], geometry).kind).toBeNull()
    expect(caught([10.9, 10, 0], geometry, { view: seen(100) }).kind).toBeNull()
  })
  it('prefers a vertex to an edge or grid and supports free positioning', () => {
    const geometry = targets({
      points: [{ point: [1, 1, 0], kind: 'vertex' }],
      lines: [
        [
          [0, 1.2, 0],
          [3, 1.2, 0],
        ],
      ],
    })
    expect(caught([1.2, 1.2, 0], geometry, { grid: 10 })).toMatchObject({ point: [1, 1, 0], kind: 'vertex' })
    expect(caught([1.2, 1.2, 0], geometry, { geometry: false })).toMatchObject({ point: [1.2, 1.2, 0], kind: null })
  })
  it('snaps a move along a tilted axis to features on its line and to grid steps from the anchor', () => {
    const along: Vec3 = [Math.SQRT1_2, 0, Math.SQRT1_2]
    const move: Partial<SnapOptions> = { view: front, grid: 5, anchor: [1, 2, 3], along, guides: true }
    const at = (d: number) => [1 + along[0] * d, 2, 3 + along[2] * d] as Vec3
    const hit = caught(at(7.5), targets({ points: [{ point: at(7), kind: 'vertex' }] }), move)
    expect(hit.kind).toBe('vertex')
    close(hit.point, at(7))
    // The same screen position behind the line is not reached by the move.
    const behind = targets({ points: [{ point: [at(7)[0], 9, at(7)[2]], kind: 'vertex' }] })
    const grid = caught(at(7.6), behind, move)
    expect(grid.kind).toBe('grid')
    close(grid.point, at(10))
    const [x, , z] = at(12)
    const edge = targets({
      lines: [
        [
          [x, -5, z + 4],
          [x, 9, z - 4],
        ],
      ],
    })
    const crossing = caught(at(12.6), edge, move)
    expect(crossing.kind).toBe('edge')
    close(crossing.point, at(12))
    close(caught(at(12.6), targets(), { ...move, grid: 0 }).point, at(12.6))
  })
  it('finds segment midpoints, edge projections and intersections', () => {
    const line = (points: [number, number][]) => sketchSnapGeometry({ id: 'a', name: 'a', closed: false, points })
    const g = line([
      [0, 0],
      [20, 0],
    ])
    expect(caught([10, 0.4, 0], g)).toMatchObject({ point: [10, 0, 0], kind: 'midpoint' })
    expect(caught([7, 0.4, 0], g)).toMatchObject({ point: [7, 0, 0], kind: 'edge' })
    const crossing = line([
      [7, -10],
      [7, 14],
    ])
    expect(resolveModelingSnap([7.1, 0.4, 0], [{ geometry: g }, { geometry: crossing }], options)).toMatchObject({
      point: [7, 0, 0],
      kind: 'intersection',
    })
  })
  it('snaps to analytic circles, excluding tessellation vertices and the missing part of arcs', () => {
    const round = (kind: 'circle' | 'arc', sweep: number) =>
      sketchSnapGeometry({
        id: 'c',
        name: 'c',
        closed: true,
        points: [[99, 99]],
        analytic: { kind, center: [0, 0], radius: 10, start: 0, sweep },
      })
    const g = round('circle', 360)
    expect(g.points).toHaveLength(5)
    expect(caught([0.3, 0.4, 0], g)).toMatchObject({ point: [0, 0, 0], kind: 'center' })
    const result = caught([7.2, 7.2, 0], g)
    expect(result.kind).toBe('edge')
    expect(Math.hypot(...result.point)).toBeCloseTo(10)
    expect(caught([-7.2, -7.2, 0], round('arc', 90)).kind).toBeNull()
  })
  it('does not snap to a feature outside the locked axis', () => {
    const g = targets({ points: [{ point: [10, 0.2, 0], kind: 'vertex' }] })
    expect(caught([9.8, 0, 0], g, { anchor: [0, 0, 0], along: 0 }).kind).toBeNull()
  })
  it('keeps the height of a level move', () => {
    const g = targets({
      points: [
        { point: [10, 0, 0], kind: 'vertex' },
        { point: [10.3, 0, 5], kind: 'vertex' },
      ],
    })
    expect(caught([10.1, 0, 5], g, { level: true })).toMatchObject({ kind: 'vertex', point: [10.3, 0, 5] })
  })
  it('aligns to the anchor and quantizes only unlocked grid coordinates', () => {
    expect(caught([7, 0.4, 0], targets(), { guides: true, anchor: [0, 0, 0], gridAxes: [0, 1] })).toEqual({
      point: [7, 0, 0],
      kind: 'axis',
      guide: [
        [0, 0, 0],
        [7, 0, 0],
      ],
    })
    expect(caught([7.4, 0, 0], targets(), { grid: 1, guides: true, anchor: [0, 0, 0], gridAxes: [0] }).point).toEqual([
      7, 0, 0,
    ])
    expect(caught([-27, 2, 7], targets(), { grid: 25.4, gridAxes: [0] })).toMatchObject({
      point: [-25.4, 2, 7],
      kind: 'grid',
    })
  })
  it('catches loose points and refuses targets of a shape in another plane', () => {
    const points: SnapOptions['points'] = [{ point: [0, 0, 0], kind: 'origin' }]
    expect(resolveModelingSnap([0.2, 0.3, 0], [], { ...options, points })).toMatchObject({
      point: [0, 0, 0],
      kind: 'origin',
    })
    const geometry = targets({ points: [{ point: [1, 2, 0], kind: 'vertex' }] })
    const plane = { origin: [10, 0, 0], u: [0, 1, 0], v: [0, 0, 1] } as { origin: Vec3; u: Vec3; v: Vec3 }
    expect(resolveModelingSnap([10.2, 1.1, 9], [{ geometry, plane }], options)).toMatchObject({
      point: [10, 1, 2],
      kind: 'vertex',
    })
  })
})
describe('cell units', () => {
  it('converts display units without changing model dimensions', () => {
    expect(convertGridSize(1, 'in', 'mm')).toBe(25.4)
    expect(convertGridSize(25.4, 'mm', 'in')).toBe(1)
    expect(convertGridSize(1, 'm', 'cm')).toBe(100)
  })
  it('rejects invalid and unbounded grid sizes', () => {
    for (const value of [NaN, Infinity, 0, -1, 1e7]) expect(validGridStep(value)).toBe(false)
    expect(validGridStep(0.01)).toBe(true)
  })
})

describe('construction key points', () => {
  it('finds an area centroid and a distinct bounding center of a concave polygon', () => {
    const g = sketchSnapGeometry({
      id: 'l',
      name: 'L',
      closed: true,
      points: [
        [0, 0],
        [4, 0],
        [4, 1],
        [1, 1],
        [1, 4],
        [0, 4],
      ],
    })
    const center = g.points.find(p => p.kind === 'center')!.point
    expect(center[0]).toBeCloseTo(19 / 14)
    expect(center[1]).toBeCloseTo(19 / 14)
    expect(g.points.find(p => p.kind === 'bounds-center')!.point).toEqual([2, 2, 0])
    expect(caught([center[0] + 0.01, center[1], 0], g, { radius: 2 }).kind).toBe('center')
  })
  it('exposes circle quadrants and labels the arc midpoint separately from endpoints', () => {
    const make = (kind: 'circle' | 'arc', sweep: number) =>
      sketchSnapGeometry({
        id: 'c',
        name: 'c',
        closed: kind === 'circle',
        points: [],
        analytic: { kind, center: [0, 0], radius: 10, start: 0, sweep },
      })
    expect(make('circle', 360).points.filter(p => p.kind === 'quadrant')).toHaveLength(4)
    expect(make('arc', 90).points.filter(p => p.kind === 'midpoint')).toHaveLength(1)
  })
  it('finds tangent points from an external anchor and the perpendicular foot on a segment', () => {
    const circle = targets({ arcs: [{ center: [0, 0, 0], radius: 5, start: 0, sweep: 360 }] })
    const target: Vec3 = [2.5, Math.sqrt(18.75), 0]
    const tangent = caught(target, circle, { anchor: [10, 0, 0] })
    expect(tangent.kind).toBe('tangent')
    close(tangent.point, target)
    const line = targets({
      lines: [
        [
          [0, 0, 0],
          [10, 0, 0],
        ],
      ],
    })
    expect(caught([3, 0.2, 0], line, { anchor: [3, 8, 0] })).toMatchObject({
      kind: 'perpendicular',
      point: [3, 0, 0],
      guide: [
        [3, 8, 0],
        [3, 0, 0],
      ],
    })
    expect(caught([3, 0.2, 0], line, { anchor: [3, 8, 0], relations: false }).kind).toBe('edge')
  })
  it('finds circle-line and circle-circle intersections without snapping to missing arc sections', () => {
    const [first, second] = [0, 8].map(x => ({ center: [x, 0, 0] as Vec3, radius: 5, start: 0, sweep: 360 }))
    const crossing = (geometry: SnapGeometry) => caught([4.05, 3.02, 0], geometry)
    const line: [Vec3, Vec3] = [
      [-10, 3, 0],
      [10, 3, 0],
    ]
    for (const geometry of [targets({ lines: [line], arcs: [first!] }), targets({ arcs: [first!, second!] })]) {
      const hit = crossing(geometry)
      expect(hit.kind).toBe('intersection')
      close(hit.point, [4, 3, 0])
    }
    expect(crossing(targets({ arcs: [{ ...first!, sweep: -90 }, second!] })).kind).not.toBe('intersection')
  })
  it('allows keypoint snaps to be disabled separately from edge snapping', () => {
    const g = targets({
      points: [{ point: [5, 0, 0], kind: 'midpoint' }],
      lines: [
        [
          [0, 0, 0],
          [10, 0, 0],
        ],
      ],
    })
    expect(caught([5, 0.1, 0], g, { keypoints: false })).toMatchObject({ kind: 'edge', point: [5, 0, 0] })
  })
})
it('selects the closest center instead of a farther vertex at small screen sizes', () => {
  const g = targets({
    points: [
      { point: [0, 0, 0], kind: 'vertex' },
      { point: [0.4, 0.4, 0], kind: 'center' },
    ],
  })
  expect(caught([0.4, 0.4, 0], g)).toMatchObject({ kind: 'center', point: [0.4, 0.4, 0] })
})
it('finds intersections in vertical planes but rejects merely projected crossings', () => {
  const crossed = (depth: number) =>
    targets({
      lines: [
        [
          [0, 0, 0],
          [10, 0, 10],
        ],
        [
          [0, depth, 10],
          [10, depth, 0],
        ],
      ],
    })
  expect(caught([5, 0, 5], crossed(0), { view: front })).toMatchObject({ kind: 'intersection', point: [5, 0, 5] })
  expect(caught([5, 0, 5], crossed(2), { view: front }).kind).not.toBe('intersection')
})

it('preserves analytic arc snaps in a serialized rotated workplane', () => {
  const geometry = structuredClone(targets({ arcs: [{ center: [0, 0, 0], radius: 5, start: 0, sweep: 90 }] }))
  const plane = { origin: [10, 0, 0], u: [0, 1, 0], v: [0, 0, 1] } as { origin: Vec3; u: Vec3; v: Vec3 }
  const result = resolveModelingSnap([10, 2.5, 2.5], [{ geometry, plane }], {
    ...options,
    view: snapView(p => [p[1], p[2]]),
    anchor: [10, 0, 0],
  })
  expect(result.kind).toBe('edge')
  close(result.point, [10, 5 / Math.sqrt(2), 5 / Math.sqrt(2)])
})

it('keeps retained rational edges exact after cloning and respects every degree-one knot span', () => {
  const retained = (curve: NurbsCurve) =>
    sketchSnapGeometry({ id: 'r', name: 'Curve', closed: false, points: [], retainedProfile: { loops: [[curve]] } })
  const geometry = structuredClone(
    retained({
      degree: 2,
      knots: [0, 0, 0, 1, 1, 1],
      controlPoints: [
        [10, 0],
        [10, 10],
        [0, 10],
      ],
      weights: [1, Math.SQRT1_2, 1],
    }),
  )
  expect(geometry.curves).toHaveLength(1)
  expect(geometry.curves[0]!.breaks).toEqual(Array.from({ length: 17 }, (_, i) => i / 16))
  close(geometry.points.find(p => p.kind === 'midpoint')!.point, [Math.SQRT1_2 * 10, Math.SQRT1_2 * 10, 0])
  // Between two breaks the chord passes inside of the circle.
  const angle = (5.5 / 16) * (Math.PI / 2)
  const hit = caught([9.95 * Math.cos(angle), 9.95 * Math.sin(angle), 0], geometry, { view: seen(100) })
  expect(hit.kind).toBe('edge')
  expect(Math.hypot(hit.point[0], hit.point[1])).toBeCloseTo(10, 10)
  const lines = retained({
    degree: 1,
    knots: [0, 0, 0.25, 1, 1],
    controlPoints: [
      [0, 0],
      [5, 0],
      [5, 10],
    ],
    weights: [1, 1, 1],
  })
  expect(lines.curves).toEqual([])
  expect(lines.lines).toEqual([
    [
      [0, 0, 0],
      [5, 0, 0],
    ],
    [
      [5, 0, 0],
      [5, 10, 0],
    ],
  ])
})

it('keeps snap points of a curve whose domain width rounds up inside the domain', () => {
  const [a, b] = [-0.8656357558875988, 0.8474337369372327]
  // The premise: the plain sum passes the end, where the curve has no point.
  expect(a + (b - a)).toBeGreaterThan(b)
  const curve = {
    degree: 2,
    knots: [a, a, a, b, b, b],
    controlPoints: [
      [0, 0],
      [5, 8],
      [10, 0],
    ],
    weights: [1, 1, 1],
  }
  const geometry = sketchSnapGeometry({
    id: 's',
    name: 'Spline',
    closed: false,
    points: [],
    retainedProfile: { loops: [[curve]] },
  })
  expect(geometry.curves[0]!.breaks.at(-1)).toBe(b)
  expect(caught([10.1, 0, 0], geometry)).toMatchObject({ point: [10, 0, 0], kind: 'vertex' })
})
