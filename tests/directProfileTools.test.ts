import { describe, expect, it } from 'vitest'
import { directCornerTool, directRevolveTool, applyDirectRevolve } from '../src/app/directProfileTools'
import {
  DirectHistory,
  emptyDirectDocument,
  extrudeDirectSketch,
  parseDirectDocument,
  type DirectSketch,
} from '../src/app/directModeling'
import { editSketchDimension, editSketchDimensions, sketchDimensions, sketchNodes } from '../src/app/directDimensions'
import { offsetSketch, transformSketch } from '../src/app/directSketchGeometry'
import { ellipseSketch, profileCorners, sketchProfile, withRetainedProfile } from '../src/app/retainedSketchProfile'
import { authorBrepProfile, booleanBrepProfiles, roundBrepProfileCorner } from '../src/kernel/geometry/brepProfile'
import { inspectPolygonMesh } from '../src/kernel/geometry/polygon'
const square: DirectSketch = {
  id: 's',
  name: 'Square',
  closed: true,
  points: [
    [0, 0],
    [10, 0],
    [10, 10],
    [0, 10],
  ],
}
const area = (s: DirectSketch) =>
  Math.abs(
    s.points.reduce((sum, p, i) => {
      const q = s.points[(i + 1) % s.points.length]
      return sum + p[0] * q[1] - p[1] * q[0]
    }, 0),
  ) / 2
const opts = { axis: 'y' as const, offset: 0, angle: 360, segments: 64 }
describe('direct corner and revolve operations', () => {
  it('fillets a corner with the requested radius, tangent endpoints and either winding', () => {
    for (const s of [square, { ...square, points: [...square.points].reverse() }]) {
      const result = directCornerTool(s, 0, 2, 'fillet')
      expect(area(result)).toBeCloseTo(100 - 4 + Math.PI, 2)
      const report = inspectPolygonMesh(extrudeDirectSketch(result, 5, 'body').mesh)
      expect(report.closed).toBe(true)
      expect(report.signedVolumeMm3).toBeCloseTo(area(result) * 5)
    }
    const rounded = directCornerTool(square, 0, 2, 'fillet')
    expect(rounded.points[0][1]).toBeCloseTo(2)
    expect(rounded.points[18][0]).toBeCloseTo(2)
    expect(square.points).toHaveLength(4)
  })
  it('rounds the corners of a retained profile and of its holes exactly', () => {
    // A square with an elliptical bite and a square hole.
    const bite = ellipseSketch({ center: [0, 0], radiusA: 6, radiusB: 4, rotation: 0 }).retainedProfile!
    const outer = booleanBrepProfiles(
      authorBrepProfile({ kind: 'polygon', rings: [square.points] }),
      bite,
      'difference',
    )
    const hole = authorBrepProfile({
      kind: 'polygon',
      rings: [
        [
          [7, 7],
          [9, 7],
          [9, 9],
          [7, 9],
        ],
      ],
    })
    const sketch = withRetainedProfile(square, booleanBrepProfiles(outer, hole, 'difference'))
    const before = structuredClone(sketch),
      corners = profileCorners(sketch.retainedProfile!)
    expect(corners).toHaveLength(9)
    const at = (x: number, y: number) => corners.findIndex(c => Math.hypot(c.point[0] - x, c.point[1] - y) < 1e-6)
    const change = (index: number, radius: number) => {
      const next = directCornerTool(sketch, index, radius, 'fillet')
      expect(profileCorners(next.retainedProfile!)).toHaveLength(8)
      return next.retainedProfile!.areaMm2 - sketch.retainedProfile!.areaMm2
    }
    const right = 1 - Math.PI / 4
    expect(change(at(10, 10), 2)).toBeCloseTo(-4 * right, 6)
    expect(change(at(7, 7), 0.5)).toBeCloseTo(0.25 * right, 6)
    // Between the ellipse and a side.
    expect(change(at(6, 0), 1)).toBeLessThan(0)
    expect(() => directCornerTool(sketch, at(6, 0), 40, 'fillet')).toThrow(/Round/)
    expect(() => directCornerTool(sketch, 9, 1, 'fillet')).toThrow(/corner of the profile/)
    expect(sketch).toEqual(before)
  })
  it('creates an outward semicircular DogEar and a closed extrudable contour', () => {
    const relief = directCornerTool(square, 0, 2, 'dogear')
    expect(area(relief)).toBeCloseTo(100 + 2 * Math.PI - 4, 2)
    expect(Math.min(...relief.points.map(p => p[0]))).toBeLessThan(0)
    expect(Math.min(...relief.points.map(p => p[1]))).toBeLessThan(0)
    expect(inspectPolygonMesh(extrudeDirectSketch(relief, 3, 'body').mesh).closed).toBe(true)
    expect(area(directCornerTool({ ...square, points: [...square.points].reverse() }, 3, 2, 'dogear'))).toBeCloseTo(
      area(relief),
    )
  })
  it('rounds a concave corner and rejects oversized, collinear and unsupported relief corners', () => {
    const l: DirectSketch = {
      ...square,
      points: [
        [0, 0],
        [10, 0],
        [10, 4],
        [4, 4],
        [4, 10],
        [0, 10],
      ],
    }
    expect(area(directCornerTool(l, 3, 1, 'fillet'))).toBeGreaterThan(area(l))
    expect(() => directCornerTool(square, 0, 10, 'fillet')).toThrow('adjacent')
    expect(() => directCornerTool(square, 0, NaN, 'fillet')).toThrow('Radius')
    expect(() => directCornerTool({ ...square, closed: false }, 0, 1, 'fillet')).toThrow('closed')
    expect(() =>
      directCornerTool(
        {
          ...square,
          points: [
            [0, 0],
            [10, 0],
            [5, 8],
          ],
        },
        0,
        1,
        'dogear',
      ),
    ).toThrow('right-angle')
    expect(() =>
      directCornerTool(
        {
          ...square,
          points: [
            [0, 0],
            [5, 0],
            [10, 0],
            [10, 10],
            [0, 10],
          ],
        },
        1,
        1,
        'fillet',
      ),
    ).toThrow('collinear')
  })
  it('revolves a profile touching either axis into a cylinder with correct bounds and volume', () => {
    for (const axis of ['x', 'y'] as const)
      for (const side of [1, -1]) {
        const s = { ...square, points: square.points.map(p => [p[0] * side, p[1] * side] as [number, number]) }
        const body = directRevolveTool(s, { ...opts, axis }),
          report = inspectPolygonMesh(body.mesh)
        expect(report.closed).toBe(true)
        expect(report.signedVolumeMm3 / (Math.PI * 1000)).toBeCloseTo(1, 2)
        const z = body.mesh.positions.filter((_, i) => i % 3 === 2)
        expect(Math.min(...z)).toBeCloseTo(-10)
        expect(Math.max(...z)).toBeCloseTo(10)
      }
  })
  it('caps partial and negative revolutions and supports an offset axis', () => {
    for (const angle of [180, -180, 90]) {
      const b = directRevolveTool(square, { ...opts, offset: -2, angle }),
        r = inspectPolygonMesh(b.mesh)
      expect(r.closed).toBe(true)
      expect(r.signedVolumeMm3 / ((Math.PI * (144 - 4) * 10 * Math.abs(angle)) / 360)).toBeCloseTo(1, 2)
    }
    expect(() => directRevolveTool(square, { ...opts, offset: 5 })).toThrow('crosses')
    expect(() => directRevolveTool(square, { ...opts, angle: 0 })).toThrow()
    expect(() => directRevolveTool(square, { ...opts, segments: 1 })).toThrow()
  })
  it('confirms revolve add/cut atomically with undo/redo and independent source sketches', () => {
    const d = emptyDirectDocument()
    d.sketches.push(square, {
      ...square,
      id: 'hole',
      points: [
        [0, 0],
        [2, 0],
        [2, 10],
        [0, 10],
      ],
    })
    const solid = applyDirectRevolve(d, 's', opts, 'new', '', 'body'),
      history = new DirectHistory(solid)
    const cut = applyDirectRevolve(solid, 'hole', opts, 'difference', 'body', 'unused')
    expect(cut.bodies).toHaveLength(1)
    expect(inspectPolygonMesh(cut.bodies[0].mesh).closed).toBe(true)
    expect(inspectPolygonMesh(cut.bodies[0].mesh).signedVolumeMm3 / (Math.PI * 960)).toBeCloseTo(1, 2)
    history.commit(cut)
    expect(history.undo()).toEqual(solid)
    expect(history.redo()).toEqual(cut)
    const restored = applyDirectRevolve(cut, 'hole', opts, 'union', 'body', 'unused')
    expect(inspectPolygonMesh(restored.bodies[0].mesh).signedVolumeMm3).toBeCloseTo(
      inspectPolygonMesh(solid.bodies[0].mesh).signedVolumeMm3,
    )
    expect(cut.sketches).toEqual(d.sketches)
    expect(() => applyDirectRevolve(solid, 's', opts, 'difference', 'missing', 'unused')).toThrow('target')
  })
})

import { prepareSolidProfile } from '../src/kernel/solidProfilePreparation'
describe('native profile preparation', () => {
  const document = () => ({
    ...emptyDirectDocument(),
    sketches: [
      {
        id: 'a',
        name: 'First',
        closed: false,
        points: [
          [10, 10],
          [10, 0],
        ] as [number, number][],
      },
      {
        id: 'b',
        name: 'Second',
        closed: false,
        points: [
          [0, 0],
          [0, 10],
        ] as [number, number][],
      },
      {
        id: 'c',
        name: 'Third',
        closed: false,
        points: [
          [0, 10],
          [10, 10],
        ] as [number, number][],
      },
      {
        id: 'd',
        name: 'Fourth',
        closed: false,
        points: [
          [10, 0],
          [0, 0],
        ] as [number, number][],
      },
    ],
  })
  it('orders reversed inputs and produces a closed extrudable profile with preserved identity', () => {
    const d = document(),
      before = structuredClone(d),
      r = prepareSolidProfile(d, ['a', 'c', 'd', 'b'], 0)
    expect(r.report.accepted).toBe(true)
    expect(d).toEqual(before)
    expect(r.document.sketches).toHaveLength(1)
    expect(r.document.sketches[0].id).toBe('a')
    const mesh = extrudeDirectSketch(r.document.sketches[0], 5, 'body').mesh,
      report = inspectPolygonMesh(mesh)
    expect(report.closed).toBe(true)
    expect(report.signedVolumeMm3).toBeCloseTo(500)
  })
  it('keeps both original gap endpoints as an explicit connector and refuses below tolerance', () => {
    const d = {
      ...emptyDirectDocument(),
      sketches: [
        {
          id: 'a',
          name: 'Gap',
          closed: false,
          points: [
            [0, 0],
            [10, 0],
            [10, 10],
            [0, 10],
            [0, 0.1],
          ] as [number, number][],
        },
      ],
    }
    const refused = prepareSolidProfile(d, ['a'], 0.09)
    expect(refused.report.accepted).toBe(false)
    expect(refused.document).toEqual(d)
    expect(refused.report.defects).toHaveLength(2)
    const accepted = prepareSolidProfile(d, ['a'], 0.11)
    expect(accepted.report.accepted).toBe(true)
    expect(accepted.report.points).toEqual(d.sketches[0].points)
    expect(accepted.report.connectors).toHaveLength(1)
  })
  it('refuses ambiguous endpoint connectivity', () => {
    const d = document()
    d.sketches.push({
      id: 'branch',
      name: 'Branch',
      closed: false,
      points: [
        [10, 0],
        [20, 0],
      ],
    })
    const result = prepareSolidProfile(
      d,
      d.sketches.map(s => s.id),
      0,
    )
    expect(result.report.accepted).toBe(false)
    expect(result.report.defects.some(d => d.kind === 'ambiguous')).toBe(true)
    expect(result.document).toEqual(d)
  })
  it('refuses mixed planes and reports gaps in open analytic arcs', () => {
    const d = document()
    Object.assign(d.sketches[0], { plane: { origin: [0, 0, 5], u: [1, 0, 0], v: [0, 1, 0] } })
    expect(() => prepareSolidProfile(d, ['a', 'b'], 0)).toThrow('plane')
    Object.assign(d.sketches[0], { plane: { v: [0, 1, 0], origin: [0, 0, 0], u: [1, 0, 0] } })
    expect(prepareSolidProfile(d, ['a', 'b', 'c', 'd'], 0).report.accepted).toBe(true)
    Object.assign(d.sketches[0], { analytic: { kind: 'arc', center: [0, 0], radius: 1, start: 0, sweep: 90 } })
    expect(prepareSolidProfile(d, ['a'], 0).report.reason).toBe('endpoint-topology')
  })
})

it('returns located crossing segments without modifying the source profile', () => {
  const document = {
    ...emptyDirectDocument(),
    sketches: [
      {
        id: 'crossing',
        name: 'Crossing',
        closed: false,
        points: [
          [0, 0],
          [2, 2],
          [0, 2],
          [2, 0],
          [0, 0],
        ] as [number, number][],
      },
    ],
  }
  const result = prepareSolidProfile(document, ['crossing'], 0)
  expect(result.report.accepted).toBe(false)
  expect(result.document).toEqual(document)
  expect(result.report.segmentDefect).toEqual({
    kind: 'intersection',
    segments: [
      { index: 0, a: [0, 0], b: [2, 2] },
      { index: 2, a: [0, 2], b: [2, 0] },
    ],
  })
})

it('assembles arcs and lines without consulting display chords, preserving identity and JSON', () => {
  const document = {
    ...emptyDirectDocument(),
    sketches: [
      {
        id: 'arc',
        name: 'Semicircle',
        closed: false,
        points: [
          [999, 999],
          [998, 998],
        ] as [number, number][],
        analytic: { kind: 'arc' as const, center: [0, 0] as [number, number], radius: 2, start: 0, sweep: 180 },
      },
      {
        id: 'line',
        name: 'Diameter',
        closed: false,
        points: [
          [-2, 0],
          [2, 0],
        ] as [number, number][],
      },
    ],
  }
  const before = structuredClone(document),
    result = prepareSolidProfile(document, ['arc', 'line'], 0)
  expect(result.report.accepted).toBe(true)
  expect(document).toEqual(before)
  const sketch = result.document.sketches[0]
  expect(sketch.id).toBe('arc')
  expect(sketch.analytic).toBeUndefined()
  expect(sketch.retainedProfile!.areaMm2).toBeCloseTo(2 * Math.PI, 10)
  expect(sketch.retainedProfile!.loops[0].filter(c => c.degree === 2)).toHaveLength(2)
  expect(result.document.sketches).toHaveLength(1)
  expect(parseDirectDocument(JSON.stringify(result.document)).sketches[0].retainedProfile).toEqual(
    sketch.retainedProfile,
  )
})

it('offsets an ellipse as one smooth boundary that extrudes to smooth walls', () => {
  const sketch = {
    id: 'ellipse',
    name: 'Ellipse',
    closed: true,
    ...ellipseSketch({ center: [3, -2], radiusA: 12, radiusB: 7, rotation: 20 }),
  } as DirectSketch
  for (const distance of [2.5, -2]) {
    const moved = offsetSketch(sketch, distance).retainedProfile!
    expect(moved.loops).toHaveLength(1)
    // A polygon within the same bound needs about a hundred sides.
    expect(moved.loops[0]!.length).toBeLessThanOrEqual(16)
    expect(moved.loops[0]!.every(curve => curve.degree === 3)).toBe(true)
    // Steiner's formula with the perimeter of the ellipse.
    const steps = 4000
    let perimeter = 0
    for (let i = 0; i < steps; i++) {
      const t = (2 * Math.PI * (i + 0.5)) / steps
      perimeter += (Math.hypot(12 * Math.sin(t), 7 * Math.cos(t)) * 2 * Math.PI) / steps
    }
    expect(moved.areaMm2).toBeCloseTo(Math.PI * (12 * 7 + distance ** 2) + distance * perimeter, 1)
  }
})

it('keeps an offset smooth where the tight ends of the ellipse disappear', () => {
  const sketch = {
    id: 'ellipse',
    name: 'Ellipse',
    closed: true,
    ...ellipseSketch({ center: [3, -2], radiusA: 12, radiusB: 7, rotation: 20 }),
  } as DirectSketch
  // The ends turn with a radius of 49 / 12, less than the distance.
  const moved = offsetSketch(sketch, -5.5).retainedProfile!
  expect(moved.loops).toHaveLength(1)
  expect(moved.loops[0]!.length).toBeLessThanOrEqual(12)
  expect(moved.loops[0]!.every(curve => curve.degree === 3)).toBe(true)
})

it('drives an outline with curves by its dimensions and keeps them in the document', () => {
  const base = {
    id: 'plate',
    name: 'Plate',
    closed: true,
    points: [
      [0, 0],
      [40, 0],
      [40, 20],
      [0, 20],
    ],
  } as DirectSketch
  const rounded = withRetainedProfile(base, roundBrepProfileCorner(sketchProfile(base), { loop: 0, preceding: 0 }, 5))
  const nodes = sketchNodes(rounded)
  expect(nodes.arcs).toHaveLength(1)
  const arc = nodes.arcs[0]!,
    at = (x: number, y: number) => nodes.points.findIndex(p => Math.hypot(p[0] - x, p[1] - y) < 1e-6)
  const sketch: DirectSketch = {
    ...rounded,
    dimensions: [
      { kind: 'horizontal', a: at(0, 20), b: at(40, 20) },
      { kind: 'diameter', a: arc },
    ],
  }
  const value = (s: DirectSketch, i: number) => sketchDimensions(s).measurements[i]!.value!
  expect(value(sketch, 0)).toBeCloseTo(40, 9)
  expect(value(sketch, 1)).toBeCloseTo(10, 9)
  const wider = editSketchDimension(sketch, 0, 52)
  expect(value(wider, 0)).toBeCloseTo(52, 9)
  expect(value(wider, 1)).toBeCloseTo(10, 9)
  expect(wider.retainedProfile!.areaMm2).toBeCloseTo(52 * 20 - (1 - Math.PI / 4) * 25, 6)
  const both = editSketchDimensions(
    sketch,
    new Map([
      [0, 30],
      [1, 16],
    ]),
  )
  expect(both.retainedProfile!.areaMm2).toBeCloseTo(30 * 20 - (1 - Math.PI / 4) * 64, 6)
  expect(() => editSketchDimension(sketch, 1, 90)).toThrow()
  // Dimensions follow the sketch through a move and the document.
  const moved = transformSketch(wider, [3, 4], 30, 1)
  expect(moved.dimensions).toEqual(sketch.dimensions)
  expect(value(moved, 1)).toBeCloseTo(10, 9)
  const document = { version: 1, sketches: [wider], bodies: [] }
  const read = parseDirectDocument(JSON.stringify(document)).sketches[0]!
  expect(read.dimensions).toEqual(sketch.dimensions)
  expect(value(read, 0)).toBeCloseTo(52, 9)
})
