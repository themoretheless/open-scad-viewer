import { beforeAll, describe, expect, it } from 'vitest'
import type { Point2 } from '../src/app/directModeling'
import { worldPoint, type SketchPlane } from '../src/app/directSketchGeometry'
import {
  projectBrepFaceToPlane,
  projectPolygonFaceToPlane,
  projectSketchToPlane,
  type ProjectionBrep,
} from '../src/app/sketchProjection'
import { DirectInputError, presentKernelError } from '../src/i18n/kernelErrors'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { cross3, dot3, type Vec3 } from '../src/kernel/geometry/math3d'
import { sub } from '../src/kernel/pathPlacementMath'
import { sampleSolidNurbsCurve } from '../src/kernel/solidNurbs'

beforeAll(warmGeometryKernel)

const TOL = 1e-9
const xy = (z = 0): SketchPlane => ({ origin: [0, 0, z], u: [1, 0, 0], v: [0, 1, 0] })
// Parallel to XY but rotated 90 degrees and seen from below (normal -Z).
const flippedXY: SketchPlane = { origin: [5, 5, -7], u: [0, 1, 0], v: [1, 0, 0] }
const xz: SketchPlane = { origin: [0, 0, 0], u: [1, 0, 0], v: [0, 0, 1] }
const code = (fn: () => unknown) => {
  try {
    fn()
  } catch (e) {
    return e instanceof DirectInputError ? e.code : String(e)
  }
  return 'no error'
}
const close = (a: Point2, b: Point2) => expect(Math.hypot(a[0] - b[0], a[1] - b[1])).toBeLessThan(TOL)
const arcEnd = (c: { center: Point2; radius: number; start: number; sweep: number }): Point2 => {
  const t = ((c.start + c.sweep) * Math.PI) / 180
  return [c.center[0] + c.radius * Math.cos(t), c.center[1] + c.radius * Math.sin(t)]
}

describe('sketch contour projection', () => {
  it('projects polyline segments exactly onto parallel and oblique planes', () => {
    const square = {
      closed: true,
      points: [
        [0, 0],
        [10, 0],
        [10, 10],
        [0, 10],
      ] as Point2[],
      plane: xy(3),
    }
    const same = projectSketchToPlane(square, xy())
    same.points.forEach((p, i) => close(p, square.points[i]!))
    expect(same.closed).toBe(true)
    // Oblique plane: lines stay lines; the projected point is the foot of the perpendicular.
    const tilted: SketchPlane = { origin: [0, 0, 0], u: [1, 0, 0], v: [0, Math.SQRT1_2, Math.SQRT1_2] }
    const oblique = projectSketchToPlane(square, tilted)
    oblique.points.forEach((p, i) => {
      const w = worldPoint(square.points[i]!, square.plane)
      close(p, [w[0], (w[1] + w[2]) * Math.SQRT1_2])
    })
    expect(oblique.plane).toEqual(tilted)
  })

  it('projects circles and arcs from a parallel plane, reversing the sweep when seen from behind', () => {
    const arc = { kind: 'arc' as const, center: [2, 3] as Point2, radius: 4, start: 0, sweep: 90 }
    const src = { closed: false, points: [] as Point2[], analytic: arc, plane: xy(10) }
    const out = projectSketchToPlane(src, flippedXY).analytic!
    expect(out.radius).toBeCloseTo(4, 12)
    // World arc end points must match after mapping back through the target plane.
    const startWorld = worldPoint([6, 3], xy(10)),
      endWorld = worldPoint([2, 7], xy(10))
    const toTarget = (w: number[]): Point2 => [w[1]! - 5, w[0]! - 5]
    close(
      [
        out.center[0] + 4 * Math.cos((out.start * Math.PI) / 180),
        out.center[1] + 4 * Math.sin((out.start * Math.PI) / 180),
      ],
      toTarget(startWorld),
    )
    close(arcEnd(out), toTarget(endWorld))
    expect(out.sweep).toBeCloseTo(-90, 12)
    const circle = projectSketchToPlane(
      {
        closed: true,
        points: [],
        analytic: { kind: 'circle', center: [1, 1], radius: 2, start: 0, sweep: 360 },
        plane: xy(),
      },
      xy(5),
    )
    expect(circle.analytic).toEqual({ kind: 'circle', center: [1, 1], radius: 2, start: 0, sweep: 360 })
  })

  it('keeps an arc too flat for a sketch as its exact elliptic curve', () => {
    const tilt = Math.PI / 2 - 1e-3
    const oblique: SketchPlane = { origin: [1, 2, 3], u: [0, 1, 0], v: [-Math.cos(tilt), 0, Math.sin(tilt)] }
    const arc = {
      closed: false,
      points: [] as Point2[],
      analytic: { kind: 'arc' as const, center: [4, -2] as Point2, radius: 5, start: 30, sweep: -200 },
    }
    const { curve, analytic, closed } = projectSketchToPlane(arc, oblique)
    expect([analytic, closed]).toEqual([undefined, false])
    const n = cross3(oblique.u, oblique.v)
    const samples = sampleSolidNurbsCurve(curve!, 60) as Vec3[]
    const angles = samples.map(p => {
      expect(dot3(sub(p, oblique.origin), n)).toBeCloseTo(0, 9)
      // Back along the projection direction every point lies on the source circle.
      const back = p.map((x, k) => x - (p[2]! / n[2]) * n[k]!)
      expect(Math.hypot(back[0]! - 4, back[1]! + 2)).toBeCloseTo(5, 9)
      return Math.atan2(back[1]! + 2, back[0]! - 4)
    })
    expect(angles[0]).toBeCloseTo(Math.PI / 6, 9)
    expect(angles.at(-1)).toBeCloseTo((-170 * Math.PI) / 180, 9)
  })

  it('refuses inexact and degenerate projections with registered codes', () => {
    const arc = {
      closed: false,
      points: [] as Point2[],
      analytic: { kind: 'arc' as const, center: [0, 0] as Point2, radius: 1, start: 0, sweep: 90 },
    }
    expect(code(() => projectSketchToPlane(arc, xz))).toBe('DIRECT_SKETCH_PROJECTION_INPUT')
    // A circle seen edge-on is a segment.
    const circle = { ...arc, closed: true, analytic: { ...arc.analytic, kind: 'circle' as const, sweep: 360 } }
    expect(code(() => projectSketchToPlane(circle, xz))).toBe('DIRECT_SKETCH_PROJECTION_INPUT')
    // A segment along the projection direction collapses to a point.
    const upright = {
      closed: false,
      points: [
        [0, 0],
        [0, 5],
        [3, 5],
      ] as Point2[],
      plane: xz,
    }
    expect(
      code(() =>
        projectSketchToPlane(
          {
            ...upright,
            points: [
              [0, 0],
              [0, 5],
            ],
          },
          xy(),
        ),
      ),
    ).toBe('DIRECT_SKETCH_PROJECTION_INPUT')
    expect(code(() => projectSketchToPlane({ closed: false, points: [[0, 0]] }, xy()))).toBe(
      'DIRECT_SKETCH_PROJECTION_INPUT',
    )
    const ru = presentKernelError(new DirectInputError('DIRECT_SKETCH_PROJECTION_NOT_EXACT', 'x'), 'ru')
    const en = presentKernelError(new DirectInputError('DIRECT_SKETCH_PROJECTION_NOT_EXACT', 'x'), 'en')
    expect(JSON.stringify(ru)).toContain('плоской')
    expect(JSON.stringify(en)).toContain('planar')
  })
})

describe('C7 rational projection', () => {
  const h = Math.SQRT1_2
  const oblique: SketchPlane = { origin: [0, 0, 0], u: [1, 0, 0], v: [0, h, h] }
  const onEllipse = (points: Point2[], [x0, y0]: Point2, a: number, b: number) => {
    for (const [x, y] of points) expect(((x - x0) / a) ** 2 + ((y - y0) / b) ** 2).toBeCloseTo(1, 11)
  }

  it('turns a circle on an oblique plane into an exact ellipse, seen from either side', () => {
    const circle = {
      closed: true,
      points: [] as Point2[],
      analytic: { kind: 'circle' as const, center: [2, 6] as Point2, radius: 5, start: 0, sweep: 360 },
    }
    const out = projectSketchToPlane(circle, oblique)
    expect([out.closed, out.analytic]).toEqual([true, undefined])
    expect(out.retainedProfile!.areaMm2).toBeCloseTo(25 * Math.PI * h, 7)
    onEllipse(out.points, [2, 6 * h], 5, 5 * h)
    const behind = projectSketchToPlane(circle, { ...oblique, u: [-1, 0, 0] })
    expect(behind.retainedProfile!.areaMm2).toBeCloseTo(25 * Math.PI * h, 7)
    onEllipse(behind.points, [-2, 6 * h], 5, 5 * h)
    // The ellipse projects on, here back to its own plane, foreshortened once more.
    const back = projectSketchToPlane(out, xy())
    onEllipse(back.points, [2, 3], 5, 2.5)
  })
})

describe('C7 face edge projection', () => {
  const h = Math.SQRT1_2
  // Half-disc face at z = 3: a line from (0,0) to (10,0), then a rational quadratic semicircle back through (5,-5).
  const line = (a: number[], b: number[]) => ({
    degree: 1,
    knots: [0, 0, 1, 1],
    controlPoints: [a, b],
    weights: [1, 1],
  })
  const semicircle = {
    degree: 2,
    knots: [0, 0, 0, 0.5, 0.5, 1, 1, 1],
    controlPoints: [
      [10, 0, 3],
      [10, -5, 3],
      [5, -5, 3],
      [0, -5, 3],
      [0, 0, 3],
    ],
    weights: [1, h, 1, h, 1],
  }
  const brep = (arc: typeof semicircle | ReturnType<typeof line>): ProjectionBrep => ({
    vertices: [{ point: [0, 0, 3] }, { point: [10, 0, 3] }],
    edges: [
      { vertices: [0, 1], curve: line([0, 0, 3], [10, 0, 3]) },
      { vertices: [1, 0], curve: arc },
    ],
    loops: [
      {
        coedges: [
          { edge: 0, reversed: false },
          { edge: 1, reversed: false },
        ],
      },
    ],
    faces: [{ outer: 0, holes: [] }],
  })

  it('projects line and circular-arc edges of a parallel face exactly', () => {
    const out = projectBrepFaceToPlane(brep(semicircle), 0, xy())
    expect(out).toHaveLength(2)
    expect(out[0]!.closed).toBe(false)
    close(out[0]!.points[0]!, [0, 0])
    close(out[0]!.points[1]!, [10, 0])
    const arc = out[1]!.analytic!
    expect(arc.kind).toBe('arc')
    close(arc.center, [5, 0])
    expect(Math.abs(arc.radius - 5)).toBeLessThan(TOL)
    expect(Math.abs(arc.sweep + 180)).toBeLessThan(1e-7)
    close(arcEnd(arc), [0, 0])
    // Seen from the flipped parallel plane the arc keeps its geometry with the sweep reversed.
    const flipped = projectBrepFaceToPlane(brep(semicircle), 0, flippedXY)[1]!.analytic!
    expect(flipped.sweep).toBeGreaterThan(0)
    close(worldPoint(flipped.center, flippedXY).slice(0, 2) as Point2, [5, 0])
  })

  it('projects a face of only lines as one closed polyline on an oblique plane', () => {
    const square: ProjectionBrep = {
      vertices: [{ point: [0, 0, 0] }, { point: [4, 0, 0] }, { point: [4, 4, 0] }, { point: [0, 4, 0] }],
      edges: [0, 1, 2, 3].map(i => ({
        vertices: [i, (i + 1) % 4] as [number, number],
        curve: line([0, 0, 0], [0, 0, 0]),
      })),
      loops: [{ coedges: [0, 1, 2, 3].map(edge => ({ edge, reversed: false })) }],
      faces: [{ outer: 0, holes: [] }],
    }
    const oblique: SketchPlane = { origin: [0, 0, 0], u: [1, 0, 0], v: [0, h, h] }
    const [poly] = projectBrepFaceToPlane(square, 0, oblique)
    expect(poly!.closed).toBe(true)
    expect(poly!.points).toHaveLength(4)
    close(poly!.points[2]!, [4, 4 * h])
  })

  it('projects a face with any rational edges as one exact profile', () => {
    // The half-disc on an oblique plane: half of an ellipse.
    const oblique: SketchPlane = { origin: [0, 0, 0], u: [1, 0, 0], v: [0, h, h] }
    const half = projectBrepFaceToPlane(brep(semicircle), 0, oblique)
    expect(half).toHaveLength(1)
    expect(half[0]!.closed).toBe(true)
    expect(half[0]!.retainedProfile!.areaMm2).toBeCloseTo(12.5 * Math.PI * h, 7)
    const conic = { ...semicircle, weights: [1, 0.5, 1, 0.5, 1] }
    expect(projectBrepFaceToPlane(brep(conic), 0, xy())[0]!.retainedProfile!.loops[0]).toHaveLength(2)
    const cubic = {
      degree: 3,
      knots: [0, 0, 0, 0, 1, 1, 1, 1],
      controlPoints: [
        [10, 0, 3],
        [10, -5, 3],
        [0, -5, 3],
        [0, 0, 3],
      ],
      weights: [1, 1, 1, 1],
    }
    const area = projectBrepFaceToPlane(brep(cubic), 0, xy())[0]!.retainedProfile!.areaMm2
    expect(area).toBeCloseTo(30, 9)
    // An edge that runs against its curve and a plane seen from below give the same region.
    const against = brep(cubic)
    against.edges[1] = {
      vertices: [0, 1],
      curve: { ...cubic, controlPoints: [...cubic.controlPoints].reverse() },
    }
    against.loops[0]!.coedges[1]!.reversed = true
    expect(projectBrepFaceToPlane(against, 0, flippedXY)[0]!.retainedProfile!.areaMm2).toBeCloseTo(30, 9)
  })

  it('refuses edge-on, curved and missing faces', () => {
    expect(code(() => projectBrepFaceToPlane(brep(semicircle), 0, xz))).toBe('DIRECT_SKETCH_PROJECTION_INPUT')
    const bent = { ...semicircle, controlPoints: semicircle.controlPoints.map((p, i) => (i === 2 ? [5, -5, 4] : p)) }
    expect(code(() => projectBrepFaceToPlane(brep(bent), 0, xy()))).toBe('DIRECT_SKETCH_PROJECTION_NOT_EXACT')
    expect(code(() => projectBrepFaceToPlane(brep(semicircle), 3, xy()))).toBe('DIRECT_SKETCH_PROJECTION_INPUT')
  })

  it('projects polyhedral face loops exactly and refuses an edge-on face', () => {
    const loops = [
      [
        [0, 0, 1],
        [3, 0, 1],
        [3, 2, 1],
      ],
    ] as [number, number, number][][]
    const [tri] = projectPolygonFaceToPlane(loops, xy(5))
    expect(tri!.closed).toBe(true)
    close(tri!.points[2]!, [3, 2])
    const vertical = [
      [
        [0, 0, 0],
        [0, 0, 3],
        [0, 2, 3],
      ],
    ] as [number, number, number][][]
    expect(code(() => projectPolygonFaceToPlane(vertical, { origin: [0, 0, 0], u: [1, 0, 0], v: [0, 0, 1] }))).toBe(
      'DIRECT_SKETCH_PROJECTION_INPUT',
    )
    expect(code(() => projectPolygonFaceToPlane([], xy()))).toBe('DIRECT_SKETCH_PROJECTION_INPUT')
  })
})
