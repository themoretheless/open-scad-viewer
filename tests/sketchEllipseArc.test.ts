import { describe, expect, it } from 'vitest'
import type { DirectSketch, Point2 } from '../src/app/directModeling'
import {
  sampleCurve,
  transformSketch,
  offsetSketch,
  xyPlane,
  type EllipseArcCurve,
} from '../src/app/directSketchGeometry'
import { editSketchDimension, sketchDimensions } from '../src/app/directDimensions'
import {
  addSketchCurveConstraint,
  resolveDependentCurveSketches,
  sketchCoincidentResidual,
  sketchCurveConstraintResidual,
  type SketchCoincidentConstraint,
  type SketchCurveConstraint,
} from '../src/app/sketchCurveConstraints'
import {
  curveAngle,
  curveHandles,
  curvePoint,
  dragCurve,
  ellipseArcFromConjugate,
  nearestOnCurve,
  osculatingCircle,
} from '../src/app/sketchCurveGeometry'
import { ellipseArcCurve } from '../src/app/sketchPrimitives'
import { projectSketchToPlane } from '../src/app/sketchProjection'
import { sketchSnapGeometry } from '../src/app/modelingSnaps'
import { sketchConstraintGlyphs } from '../src/app/sketchConstraintGlyphs'
import { prepareSolidProfile } from '../src/kernel/solidProfilePreparation'
import { applySolidPointEdit } from '../src/kernel/solidPointEdit'
import { parseDirectDocument, type DirectDocument } from '../src/app/directModeling'
import { stringifyMeshJson } from '../src/exchange/meshJson'
import { evaluateNurbsCurve } from '../src/kernel/nurbsCurve'
import { curveParts } from './support/snapParts'

const arc: EllipseArcCurve = {
  kind: 'ellipse-arc',
  center: [3, -2],
  radiusA: 8,
  radiusB: 5,
  rotation: 30,
  start: 20,
  sweep: 130,
}
const sketchOf = (analytic: EllipseArcCurve, more: Partial<DirectSketch> = {}): DirectSketch => ({
  id: 'e',
  name: 'E',
  closed: false,
  analytic,
  points: sampleCurve(analytic),
  ...more,
})
const line = (points: Point2[], id = 'l'): DirectSketch => ({ id, name: id, closed: false, points })
const gap = (p: readonly number[], q: readonly number[]) => Math.hypot(...p.map((x, i) => x - q[i]!))
const documentOf = (sketches: DirectSketch[]): DirectDocument =>
  ({ version: 1, sketches, bodies: [] }) as unknown as DirectDocument

describe('ellipse arc in a sketch', () => {
  it('samples from the kernel lie on the curve the page draws handles on', () => {
    const points = sampleCurve(arc)
    expect(gap(points[0]!, curvePoint(arc, 20))).toBeLessThan(1e-12)
    expect(gap(points.at(-1)!, curvePoint(arc, 150))).toBeLessThan(1e-12)
    expect(curveHandles(arc).map(h => h.kind)).toEqual(['center', 'radius', 'radiusB', 'start', 'end'])
    expect(curveAngle(arc, curvePoint(arc, 77))).toBeCloseTo(77, 10)
  })

  it('finds the nearest point and the closest circle', () => {
    for (let i = 0; i < 200; i++) {
      const p: Point2 = [3 + 12 * Math.sin(i * 1.7), -2 + 9 * Math.cos(i * 2.9)]
      const whole = { ...arc, start: 0, sweep: 359.9 }
      const best = Math.min(...Array.from({ length: 3600 }, (_, k) => gap(p, curvePoint(whole, k / 10))))
      const near = gap(p, nearestOnCurve(whole, p))
      expect(near).toBeLessThanOrEqual(best + 1e-9)
      expect(near).toBeGreaterThan(best - 1e-2)
    }
    const at = curvePoint(arc, 60),
      circle = osculatingCircle(arc, at)
    for (const angle of [59.9, 60, 60.1])
      expect(gap(curvePoint(arc, angle), circle.center) - circle.radius).toBeCloseTo(0, 7)
  })

  it('moves by its handles and by a similarity, and refuses an offset', () => {
    const wide = dragCurve(arc, 'radiusB', curvePoint({ ...arc, radiusB: 6 }, 90))
    expect(wide.radiusB).toBeCloseTo(6, 12)
    expect(dragCurve(arc, 'start', curvePoint(arc, 50))).toMatchObject({ start: expect.closeTo(50, 9) })
    const moved = transformSketch(sketchOf(arc), [1, 2], 90, 2, [0, 0]).analytic as EllipseArcCurve
    expect(moved).toMatchObject({ radiusA: 16, radiusB: 10, rotation: 120, start: 20, sweep: 130 })
    expect(gap(moved.center, [5, 8])).toBeLessThan(1e-12)
    expect(() => offsetSketch(sketchOf(arc), 1)).toThrow()
    const edited = applySolidPointEdit(documentOf([sketchOf(arc)]), {
      kind: 'analytic-handle',
      id: 'e',
      handle: 'center',
      point: [0, 0],
    })
    expect(edited.sketches[0]!.analytic!.center).toEqual([0, 0])
  })

  it('takes a dimension on each radius and keeps them in a saved document', () => {
    const s = sketchOf(arc, {
      dimensions: [
        { kind: 'radius', a: 0 },
        { kind: 'diameter', a: 1 },
      ],
    })
    expect(sketchDimensions(s).measurements.map(m => m.value)).toEqual([8, 10])
    const next = editSketchDimension(s, 1, 14)
    expect(next.analytic).toMatchObject({ radiusA: 8, radiusB: 7 })
    const saved = parseDirectDocument(stringifyMeshJson(documentOf([next])))
    expect(saved.sketches[0]!.analytic).toEqual(next.analytic)
    const bad = sketchOf(arc, { dimensions: [{ kind: 'radius', a: 2 }] })
    expect(() => parseDirectDocument(stringifyMeshJson(documentOf([bad])))).toThrow()
  })

  it('touches segments, shares a centre and grows by the radius no dimension holds', () => {
    const wall = line([
        [20, -10],
        [21, 10],
      ]),
      floor = line(
        [
          [-10, -20],
          [10, -20],
        ],
        'f',
      ),
      other = sketchOf({ ...arc, center: [6, 1] }, { id: 'o' })
    const all = [wall, floor, other]
    const touch: SketchCurveConstraint = { kind: 'tangent_line', ref: 'l', a: 0, b: 1 }
    const one = addSketchCurveConstraint(sketchOf(arc), touch, all)
    const two = addSketchCurveConstraint(one, { ...touch, ref: 'f' }, all)
    for (const c of two.curveConstraints!)
      expect(
        sketchCurveConstraintResidual(two.analytic!, c as typeof touch, c.ref === 'l' ? wall : floor),
      ).toBeLessThan(1e-9)
    expect(two.analytic).toMatchObject({ radiusA: 8, radiusB: 5, rotation: 30 })

    const same = addSketchCurveConstraint(sketchOf(arc), { kind: 'concentric', ref: 'o' }, all)
    expect(same.analytic!.center).toEqual([6, 1])
    const grown = addSketchCurveConstraint(same, touch, all).analytic as EllipseArcCurve
    expect(grown.radiusA / grown.radiusB).toBeCloseTo(1.6, 10)
    expect(sketchCurveConstraintResidual(grown, touch, wall)).toBeLessThan(1e-9)
    const held = addSketchCurveConstraint({ ...same, dimensions: [{ kind: 'radius', a: 1 }] }, touch, all)
    expect(held.analytic).toMatchObject({ radiusB: 5 })
    const both = {
      ...same,
      dimensions: [
        { kind: 'radius', a: 0 },
        { kind: 'radius', a: 1 },
      ],
    } as DirectSketch
    expect(() => addSketchCurveConstraint(both, touch, all)).toThrow('conflict')
    expect(() => addSketchCurveConstraint(sketchOf(arc), { kind: 'equal_radius', ref: 'o' }, all)).toThrow()
    expect(sketchConstraintGlyphs([...all, two], 1).filter(g => g.kind === 'tangent')).toHaveLength(2)
  })

  it('a vertex slides on the arc while the polyline keeps its shape', () => {
    const e = sketchOf(arc)
    const open = {
      ...line([
        [12, 12],
        [4, 6],
        [-6, 7],
      ]),
      dimensions: [
        { kind: 'length', a: 0, b: 1 },
        { kind: 'length', a: 1, b: 2 },
      ],
    } as DirectSketch
    const c: SketchCoincidentConstraint = { kind: 'coincident', ref: 'e', point: 1, target: 'curve' }
    const next = addSketchCurveConstraint(open, c, [e])
    expect(sketchCoincidentResidual(next.points, c, e)).toBeLessThan(1e-9)
    expect(gap(next.points[0]!, next.points[1]!)).toBeCloseTo(10, 5)
    const moved = sketchOf({ ...arc, radiusB: 6, center: [4, -1] })
    const after = resolveDependentCurveSketches([moved, next], ['e'])[1]!
    expect(sketchCoincidentResidual(after.points, c, moved)).toBeLessThan(1e-9)
    expect(gap(after.points[1]!, after.points[2]!)).toBeCloseTo(gap([4, 6], [-6, 7]), 5)
  })

  it('projects between planes exactly', () => {
    const c = Math.cos(1),
      s = Math.sin(1),
      tilted = { origin: [1, 2, 3], u: [1, 0, 0], v: [0, c, s] } as ReturnType<typeof xyPlane>
    const round = { kind: 'arc', center: [3, 4], radius: 5, start: 40, sweep: -200 } as const
    const to = projectSketchToPlane({ points: sampleCurve(round), closed: false, analytic: round }, tilted)
    expect(to.curve).toBeUndefined()
    expect(to.analytic!.kind).toBe('ellipse-arc')
    sampleCurve(round).forEach(([x, y], i) => {
      expect(gap(to.points[i]!, [x - 1, (y - 2) * c - 3 * s])).toBeLessThan(1e-12)
    })
    // The view from below reverses the direction.
    const below = { origin: [0, 0, 0], u: [1, 0, 0], v: [0, -1, 0] } as ReturnType<typeof xyPlane>
    const back = projectSketchToPlane(sketchOf(arc), below)
    expect(back.analytic!.sweep).toBeCloseTo(-130, 12)
    sampleCurve(back.analytic!).forEach((p, i) => {
      expect(gap(p, [sampleCurve(arc)[i]![0], -sampleCurve(arc)[i]![1]])).toBeLessThan(1e-12)
    })
    expect(ellipseArcFromConjugate([0, 0], [2, 0], [0, 3], 0, 90)).toMatchObject({ radiusA: 3, radiusB: 2 })
  })

  it('offers snaps and closes into an exact profile', () => {
    const snaps = sketchSnapGeometry(sketchOf(arc))
    expect(snaps.arcs).toHaveLength(0)
    expect(snaps.points.map(p => p.kind)).toEqual(['center', 'vertex', 'vertex', 'midpoint'])
    const { curve, start, end } = curveParts(snaps)[3]!
    const p = evaluateNurbsCurve(curve, (start + end) / 2).point
    expect(gap([p[0]!, p[1]!], nearestOnCurve(arc, [p[0]!, p[1]!]))).toBeLessThan(1e-12)
    const points = sampleCurve(arc),
      chord = line([points.at(-1)!, points[0]!])
    const { report, document } = prepareSolidProfile(documentOf([sketchOf(arc), chord]), ['e', 'l'], 0)
    const angle = (130 * Math.PI) / 180
    expect(report.accepted).toBe(true)
    expect(document.sketches[0]!.retainedProfile!.areaMm2).toBeCloseTo((40 * (angle - Math.sin(angle))) / 2, 9)
  })

  it('is an arc of a circle for equal radii', () => {
    const input = { center: [1, 2] as Point2, radiusA: 4, radiusB: 4, rotation: 10 }
    expect(ellipseArcCurve(input, 20, 90)).toMatchObject({ kind: 'arc', radius: 4, start: 30, sweep: 90 })
    expect(ellipseArcCurve({ ...input, radiusB: 3 }, 20, 90)).toMatchObject({ kind: 'ellipse-arc', start: 20 })
    expect(() => ellipseArcCurve({ ...input, radiusB: 0 }, 20, 90)).toThrow()
  })
})
