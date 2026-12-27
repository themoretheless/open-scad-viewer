import type { SnapGeometry } from '../app/modelingSnaps'
import type { NurbsCurve } from './nurbsCurve'

const finite = (n: unknown): n is number => typeof n === 'number' && Number.isFinite(n)
const vector = (v: unknown): v is number[] => Array.isArray(v) && v.length === 3 && v.every(finite)
const flat = (v: unknown) => vector(v) && v[2] === 0
const growing = (values: unknown): values is number[] =>
  Array.isArray(values) && values.every((v, i) => finite(v) && (i === 0 || v >= values[i - 1]))

function validCurve(curve: NurbsCurve | undefined, place: (v: unknown) => boolean): boolean {
  if (!curve) return false
  const { degree, knots, weights, controlPoints } = curve
  return (
    Number.isSafeInteger(degree) &&
    degree >= 1 &&
    Array.isArray(controlPoints) &&
    controlPoints.length > degree &&
    controlPoints.every(place) &&
    Array.isArray(weights) &&
    weights.length === controlPoints.length &&
    weights.every(w => finite(w) && w > 0) &&
    growing(knots) &&
    knots.length === controlPoints.length + degree + 1 &&
    knots[degree]! < knots[controlPoints.length]!
  )
}

function validTargets(
  value: unknown,
  limits: { points: number; parts: number; arcs: number },
  kinds: readonly string[],
  place: (v: unknown) => boolean,
): boolean {
  if (!value || typeof value !== 'object') return false
  const { points, lines, curves, arcs } = value as SnapGeometry
  if (![points, lines, curves, arcs].every(Array.isArray)) return false
  if (points.length > limits.points || arcs.length > limits.arcs) return false
  let parts = lines.length
  for (const item of curves) {
    if (!validCurve(item?.curve, place) || !growing(item.breaks) || item.breaks.length < 2) return false
    const { degree, knots, controlPoints } = item.curve
    if (item.breaks[0]! < knots[degree]! || item.breaks.at(-1)! > knots[controlPoints.length]!) return false
    parts += item.breaks.length - 1
  }
  return (
    parts <= limits.parts &&
    points.every(p => p && place(p.point) && kinds.includes(p.kind)) &&
    lines.every(line => Array.isArray(line) && line.length === 2 && line.every(place)) &&
    arcs.every(
      arc =>
        arc &&
        place(arc.center) &&
        finite(arc.radius) &&
        arc.radius > 0 &&
        finite(arc.start) &&
        finite(arc.sweep) &&
        Math.abs(arc.sweep) <= 360 + 1e-7,
    )
  )
}

const BODY_KINDS = ['vertex', 'midpoint', 'center', 'bounds-center']
const SKETCH_KINDS = [...BODY_KINDS, 'quadrant']

/** Targets of a body: points, lines and parts of its exact edges. */
export function validBodySnapGeometry(value: unknown, maxPoints: number, maxSegments: number): boolean {
  return validTargets(value, { points: maxPoints, parts: maxSegments, arcs: 0 }, BODY_KINDS, vector)
}

/** Targets of a sketch lie in its plane. */
export function validSketchSnapGeometry(
  value: unknown,
  maxPoints: number,
  maxSegments: number,
  maxCircles: number,
): boolean {
  return validTargets(value, { points: maxPoints, parts: maxSegments, arcs: maxCircles }, SKETCH_KINDS, flat)
}
