import type { Point2 } from './directModeling'
import type { AnalyticCurve, EllipseArcCurve, RoundCurve } from './directSketchGeometry'

const RAD = Math.PI / 180
export const isRound = (curve: AnalyticCurve): curve is RoundCurve => curve.kind !== 'ellipse-arc'

/** Radii along the curve's own axes and the turn of those axes in degrees; a circle has equal radii. */
const frame = (c: AnalyticCurve): [number, number, number] =>
  isRound(c) ? [c.radius, c.radius, 0] : [c.radiusA, c.radiusB, c.rotation * RAD]
const toLocal = (c: AnalyticCurve, p: Point2): Point2 => {
  const turn = frame(c)[2],
    x = p[0] - c.center[0],
    y = p[1] - c.center[1]
  return [x * Math.cos(turn) + y * Math.sin(turn), y * Math.cos(turn) - x * Math.sin(turn)]
}
const toSketch = (c: AnalyticCurve, x: number, y: number): Point2 => {
  const turn = frame(c)[2]
  return [c.center[0] + x * Math.cos(turn) - y * Math.sin(turn), c.center[1] + x * Math.sin(turn) + y * Math.cos(turn)]
}

/** Point at an angle in degrees; on an ellipse it is the ellipse parameter, 90 is the end of the second radius. */
export function curvePoint(c: AnalyticCurve, degrees: number): Point2 {
  const [a, b] = frame(c)
  return toSketch(c, a * Math.cos(degrees * RAD), b * Math.sin(degrees * RAD))
}

/** Angle of `curvePoint` whose point lies on the ray from the centre through `p`. */
export function curveAngle(c: AnalyticCurve, p: Point2): number {
  const [a, b] = frame(c),
    [x, y] = toLocal(c, p)
  return Math.atan2(y / b, x / a) / RAD
}

/** Distance from the centre to the curve in the direction of an angle in radians. */
export function polarRadius(c: AnalyticCurve, angle: number): number {
  if (isRound(c)) return c.radius
  const t = angle - c.rotation * RAD
  return (c.radiusA * c.radiusB) / Math.hypot(c.radiusB * Math.cos(t), c.radiusA * Math.sin(t))
}

/** Distance from the centre to the tangent line with unit normal `n`, and the point where it touches. */
export function curveSupport(c: AnalyticCurve, n: Point2): { distance: number; contact: Point2 } {
  const [a, b, turn] = frame(c),
    x = a * (n[0] * Math.cos(turn) + n[1] * Math.sin(turn)),
    y = b * (n[1] * Math.cos(turn) - n[0] * Math.sin(turn)),
    distance = Math.hypot(x, y)
  return { distance, contact: toSketch(c, (a * x) / distance, (b * y) / distance) }
}

/** Angle in radians of the point of a whole ellipse nearest to a point given in its axes. */
function nearestParameter(a: number, b: number, [x, y]: Point2): number {
  const u = Math.abs(x),
    v = Math.abs(y)
  // The nearest point shares the quadrant, where the derivative of the distance changes its sign once.
  let low = 0,
    high = Math.PI / 2
  for (let i = 0; i < 60; i++) {
    const t = (low + high) / 2,
      s = Math.sin(t),
      k = Math.cos(t)
    if ((b * b - a * a) * s * k + u * a * s - v * b * k <= 0) low = t
    else high = t
  }
  const t = (low + high) / 2
  return Math.atan2(y < 0 ? -Math.sin(t) : Math.sin(t), x < 0 ? -Math.cos(t) : Math.cos(t))
}

/** Point of the curve nearest to `p`; when that point is outside the sweep, the nearer end. */
export function nearestOnCurve(c: AnalyticCurve, p: Point2): Point2 {
  const [a, b] = frame(c)
  const angle = isRound(c) ? Math.atan2(p[1] - c.center[1], p[0] - c.center[0]) : nearestParameter(a, b, toLocal(c, p))
  const at = curvePoint(c, angle / RAD)
  if (c.kind === 'circle') return at
  const along = (((angle / RAD - c.start) * Math.sign(c.sweep)) % 360) + 360
  if (along % 360 <= Math.abs(c.sweep)) return at
  const from = curvePoint(c, c.start),
    to = curvePoint(c, c.start + c.sweep)
  return Math.hypot(p[0] - from[0], p[1] - from[1]) <= Math.hypot(p[0] - to[0], p[1] - to[1]) ? from : to
}

/** Circle that follows the curve most closely at its point nearest to `p`; a circle gives itself. */
export function osculatingCircle(c: AnalyticCurve, p: Point2): { center: Point2; radius: number } {
  if (isRound(c)) return c
  const { radiusA: a, radiusB: b } = c,
    t = curveAngle(c, nearestOnCurve(c, p)) * RAD,
    s = Math.sin(t),
    k = Math.cos(t),
    speed = Math.hypot(a * s, b * k)
  return {
    center: toSketch(c, ((a * a - b * b) / a) * k ** 3, ((b * b - a * a) / b) * s ** 3),
    radius: speed ** 3 / (a * b),
  }
}

export type CurveHandle = 'center' | 'radius' | 'radiusB' | 'start' | 'end'

/** The curve after one of its handles moved to `p`. The first radius of an ellipse also turns it. */
export function dragCurve<T extends AnalyticCurve>(curve: T, handle: CurveHandle, p: Point2): T {
  if (handle === 'center') return { ...curve, center: [...p] }
  const distance = Math.max(0.01, Math.hypot(p[0] - curve.center[0], p[1] - curve.center[1]))
  if (handle === 'radiusB') return isRound(curve) ? curve : { ...curve, radiusB: distance }
  if (handle === 'radius')
    return isRound(curve)
      ? { ...curve, radius: distance }
      : {
          ...curve,
          radiusA: distance,
          rotation: Math.atan2(p[1] - curve.center[1], p[0] - curve.center[0]) / RAD,
        }
  const angle = curveAngle(curve, p),
    turn = (sweep: number) => ((sweep % 360) + 360) % 360 || 360
  const next =
    handle === 'start'
      ? { ...curve, start: angle, sweep: turn(curve.start + curve.sweep - angle) }
      : { ...curve, sweep: turn(angle - curve.start) }
  // The ends of an ellipse arc never meet: a whole ellipse is a closed profile, not an arc.
  if (!isRound(curve)) next.sweep = Math.min(359.9, Math.max(0.1, next.sweep))
  return next
}

/**
 * Arc of the ellipse with conjugate radii `p` and `q`: the points centre + p·cos t + q·sin t for t from `start`
 * over `sweep` degrees, in terms of the axes of the ellipse.
 */
export function ellipseArcFromConjugate(
  center: Point2,
  p: Point2,
  q: Point2,
  start: number,
  sweep: number,
): EllipseArcCurve {
  const e = (p[0] + q[1]) / 2,
    f = (p[0] - q[1]) / 2,
    g = (p[1] + q[0]) / 2,
    h = (p[1] - q[0]) / 2,
    plus = Math.hypot(e, h),
    minus = Math.hypot(f, g),
    one = Math.atan2(g, f),
    two = Math.atan2(h, e),
    shift = (two - one) / 2 / RAD,
    side = plus < minus ? -1 : 1
  return {
    kind: 'ellipse-arc',
    center,
    radiusA: plus + minus,
    radiusB: Math.abs(plus - minus),
    rotation: (two + one) / 2 / RAD,
    start: side * (start + shift),
    sweep: side * sweep,
  }
}

export interface CurveHandleMark {
  kind: CurveHandle
  at: Point2
  /** An end of an open arc. */
  end: boolean
}
/** Where the handles of a curve are drawn. */
export function curveHandles(c: AnalyticCurve): CurveHandleMark[] {
  const mark = (kind: CurveHandle, at: Point2, end = false) => ({ kind, at, end })
  return [
    mark('center', c.center),
    mark('radius', curvePoint(c, 0)),
    ...(isRound(c) ? [] : [mark('radiusB', curvePoint(c, 90))]),
    ...(c.kind === 'circle'
      ? []
      : [mark('start', curvePoint(c, c.start), true), mark('end', curvePoint(c, c.start + c.sweep), true)]),
  ]
}

/** Ends of the curve with unit directions of growing angle there. */
export function curveEndTangents(c: AnalyticCurve): { at: Point2; along: Point2 }[] {
  const [a, b] = frame(c),
    origin = toSketch(c, 0, 0)
  return [c.start, c.start + c.sweep].map(angle => {
    const x = -a * Math.sin(angle * RAD),
      y = b * Math.cos(angle * RAD),
      length = Math.hypot(x, y),
      tip = toSketch(c, x / length, y / length)
    return { at: curvePoint(c, angle), along: [tip[0] - origin[0], tip[1] - origin[1]] }
  })
}
