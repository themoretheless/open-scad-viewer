import { sweepStationFrames, sweepTwistStep } from '../forma/paletteKernel.mjs'
import { DirectInputError } from '../i18n/kernelErrors'
import { evaluateNurbsCurvePoints, type NurbsCurve } from './nurbsCurve'
import { sampleCurveArrayPath } from './solidInstanceArrayCurvePath'
import { guideSweepStations, SweepGuideError, type GuidedStations, type SweepGuideReport } from './sweepGuide'
import { createPeriodicBrepSectionLoft, createRationalBrepSectionLoft, type NurbsBrep } from './geometry/brep'

type Vec3 = [number, number, number]

/** Default chordal tolerance for smooth sweep paths (C9), in mm. */
export const DEFAULT_SWEEP_PATH_TOLERANCE_MM = 0.01
const MAX_SWEEP_PATH_POINTS = 2_000

const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
const add = (a: Vec3, b: Vec3, s = 1): Vec3 => [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
const dot = (a: Vec3, b: Vec3) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
const len = (a: Vec3) => Math.hypot(a[0], a[1], a[2])
const unit = (a: Vec3): Vec3 => {
  const l = len(a) || 1
  return [a[0] / l, a[1] / l, a[2] / l]
}
const cross = (a: Vec3, b: Vec3): Vec3 => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
]
const lift = (q: readonly number[]): Vec3 => [q[0] ?? 0, q[1] ?? 0, q[2] ?? 0]

function refuse(message: string, ids: string[]): never {
  throw new DirectInputError('DIRECT_SWEEP_PATH', message, undefined, ids)
}

/** Sweep station frame: origin on the path, unit tangent `t`, and the profile axes `r`, `s`. */
export interface SweepPathFrame {
  origin: Vec3
  t: Vec3
  r: Vec3
  s: Vec3
}

/**
 * Rotation-minimizing frames along a polyline by the double reflection method
 * (Wang, Jüttler, Zheng, Liu 2008). Station tangents are the normalized sum of the
 * adjacent segment directions; the reference axis `r0` must be normal to the first
 * tangent. The frame never flips: each step is a pair of reflections, so `r` turns
 * only as much as the tangent does.
 */
export function sweepPathFrames(
  points: readonly Vec3[],
  r0: Vec3,
  closed = false,
  startTangent?: Vec3,
  endTangent?: Vec3,
): SweepPathFrame[] {
  return sweepStationFrames(points, r0, closed, startTangent, endTangent)
}

function segmentDistance(p1: Vec3, q1: Vec3, p2: Vec3, q2: Vec3): number {
  const d1 = sub(q1, p1),
    d2 = sub(q2, p2),
    r = sub(p1, p2)
  const a = dot(d1, d1),
    e = dot(d2, d2),
    f = dot(d2, r),
    c = dot(d1, r),
    b = dot(d1, d2)
  const den = a * e - b * b
  let s = den > 1e-18 ? Math.min(1, Math.max(0, (b * f - c * e) / den)) : 0
  let t = (b * s + f) / e
  if (t < 0) {
    t = 0
    s = Math.min(1, Math.max(0, -c / a))
  } else if (t > 1) {
    t = 1
    s = Math.min(1, Math.max(0, (b - c) / a))
  }
  return len(sub(add(p1, d1, s), add(p2, d2, t)))
}

/** Smallest circumradius over consecutive sample triples: the discrete curvature radius. */
export function minimumPathCurvatureRadius(points: readonly Vec3[], closed = false): number {
  const n = points.length
  let min = Infinity
  const triple = (a: Vec3, b: Vec3, c: Vec3) => {
    const ab = sub(b, a),
      bc = sub(c, b),
      ca = sub(a, c)
    const area2 = len(cross(ab, bc))
    if (area2 > 1e-18) min = Math.min(min, (len(ab) * len(bc) * len(ca)) / (2 * area2))
  }
  for (let i = 1; i + 1 < n; i++) triple(points[i - 1]!, points[i]!, points[i + 1]!)
  if (closed && n > 3) triple(points[n - 2]!, points[0]!, points[1]!)
  return min
}

/**
 * Samples an arc, circle or spline path for a solid sweep (C9) and checks that a profile
 * of radius `profileRadius` (largest distance from the path start to the profile) can travel
 * along it: the curvature radius must exceed the profile radius, and path stretches farther
 * apart along the curve than half a turn of the profile must stay more than two profile radii
 * apart, otherwise the swept tube would cut through itself. A closed path drops its repeated
 * end point. The exact end tangents are returned so the end stations stay normal to the curve.
 * A profile turned by `twist` radians along the path gets stations close enough to keep its
 * walls within the same tolerance.
 */
export function sampleSweepPath(
  curve: NurbsCurve,
  profileRadius: number,
  ids: string[],
  toleranceMm = DEFAULT_SWEEP_PATH_TOLERANCE_MM,
  twist = 0,
  maxStep?: number,
): { points: Vec3[]; closed: boolean; startTangent: Vec3; endTangent: Vec3 } {
  const sample = (step?: number) => sampleCurveArrayPath(curve, toleranceMm, message => refuse(message, ids), step)
  let sampled = sample(maxStep)
  if (twist) {
    const length = sampled.points.reduce((sum, q, i, all) => (i ? sum + len(sub(q, all[i - 1]!)) : 0), 0)
    sampled = sample(sweepTwistStep(twist, length, profileRadius, toleranceMm))
  }
  const closed = sampled.closed || !!curve.periodic
  const points = sampled.points.filter((q, i, all) => i === 0 || len(sub(q, all[i - 1]!)) > 1e-9)
  if (closed && points.length > 1 && len(sub(points[0]!, points.at(-1)!)) <= toleranceMm) points.pop()
  if (points.length < (closed ? 3 : 2)) refuse('The sweep path needs two distinct points.', ids)
  if (points.length > MAX_SWEEP_PATH_POINTS)
    refuse('The sweep path needs more than 2000 stations at this tolerance. Increase the tolerance.', ids)
  const loop = closed ? [...points, points[0]!] : points
  const minRadius = minimumPathCurvatureRadius(points, closed)
  if (!(minRadius > profileRadius * (1 + 1e-6)))
    refuse(
      `The sweep path bends tighter (radius ${minRadius.toFixed(4)} mm) than the profile radius ${profileRadius.toFixed(4)} mm.`,
      ids,
    )
  const arc = [0]
  for (let i = 1; i < loop.length; i++) arc.push(arc[i - 1]! + len(sub(loop[i]!, loop[i - 1]!)))
  const total = arc.at(-1)!,
    reach = Math.PI * profileRadius
  for (let i = 0; i + 1 < loop.length; i++)
    for (let j = i + 2; j + 1 < loop.length; j++) {
      let gap = arc[j]! - arc[i + 1]!
      if (closed) gap = Math.min(gap, total - arc[j + 1]! + arc[i]!)
      if (gap <= reach) continue
      const d = segmentDistance(loop[i]!, loop[i + 1]!, loop[j]!, loop[j + 1]!)
      if (d < 2 * profileRadius)
        refuse(
          d < toleranceMm
            ? 'The sweep path crosses itself.'
            : `The swept profile would cut through itself: path stretches come ${d.toFixed(4)} mm apart, closer than twice the profile radius.`,
          ids,
        )
    }
  const p = curve.degree,
    a = curve.knots[p]!,
    b = curve.knots[curve.knots.length - 1 - p]!
  // Second-order one-sided differences give the end tangents to ~h² accuracy.
  const h = (b - a) * 1e-5
  const [s0, s1, s2, e2, e1, e0] = evaluateNurbsCurvePoints(curve, [a, a + h, a + 2 * h, b - 2 * h, b - h, b]).map(lift)
  const oneSided = (q0: Vec3, q1: Vec3, q2: Vec3) => unit(add(add(q0, q1, -4 / 3), q2, 1 / 3).map(v => -v) as Vec3)
  return {
    points,
    closed,
    startTangent: oneSided(s0!, s1!, s2!),
    endTangent: oneSided(e0!, e1!, e2!).map(v => -v) as Vec3,
  }
}

const transformCurve = (curve: NurbsCurve, map: (q: Vec3) => Vec3): NurbsCurve => ({
  ...curve,
  controlPoints: curve.controlPoints.map(q => map(lift(q))),
})

function pathFrames(points: Vec3[], closed: boolean, startTangent: Vec3, endTangent: Vec3, twist = 0) {
  const axis = [0, 1, 2].reduce((m, i) => (Math.abs(startTangent[i]!) < Math.abs(startTangent[m]!) ? i : m), 0)
  return sweepStationFrames(
    closed ? [...points, points[0]!] : points,
    unit(cross(startTangent, [0, 1, 2].map(i => (i === axis ? 1 : 0)) as Vec3)),
    closed,
    closed ? undefined : startTangent,
    closed ? undefined : endTangent,
    closed,
    twist,
  ) as SweepPathFrame[]
}

/** A curve the profile faces; `scaled` keeps its place on the guide by growing with the distance. */
export interface SweepGuide {
  curve: NurbsCurve
  scaled: boolean
  report?: (value: SweepGuideReport) => void
}
/** Stations of a guided sweep, close enough for the walls to follow the guide within the tolerance. */
function followGuide(path: NurbsCurve, radius: number, pathId: string, tolerance: number, guide: SweepGuide) {
  let step: number | undefined
  for (;;) {
    const sampled = sampleSweepPath(path, radius, [pathId], tolerance, 0, step)
    const stations = pathFrames(sampled.points, sampled.closed, sampled.startTangent, sampled.endTangent)
    const arc = [0]
    stations.forEach((f, i) => i && arc.push(arc[i - 1]! + len(sub(f.origin, stations[i - 1]!.origin))))
    const total = arc.at(-1)!
    const led: GuidedStations = guideSweepStations({
      guide: guide.curve,
      origins: stations.map(f => f.origin),
      tangents: stations.map(f => f.t),
      closed: sampled.closed,
      radius,
      scaled: guide.scaled,
      tolerance: Math.min(tolerance, 1e-6 * Math.max(1, total)),
    })
    if (led.problem) {
      const { kind, station, at, gap } = led.problem
      throw new SweepGuideError({ kind, part: arc[station]! / total, gapMm: gap, at })
    }
    if (led.deviation > tolerance) {
      // The wall error falls with the square of the step; half a step more keeps the last round short.
      const next = (step ?? total / 16) * Math.min(0.5, 0.8 * Math.sqrt(tolerance / led.deviation))
      if (total / next > MAX_SWEEP_PATH_POINTS / 2) {
        const { at, part } = sharpestTurn(stations, led.directions, arc)
        throw new SweepGuideError({ kind: 'sharp', part, gapMm: led.deviation, at })
      }
      step = next
      continue
    }
    const sizes = led.distances.map(d => (guide.scaled ? d / led.distances[0]! : 1))
    const largest = Math.max(...sizes)
    // A grown profile must fit the bends of the path as well.
    if (largest > 1) sampleSweepPath(path, radius * largest, [pathId], tolerance, 0, step)
    const frames = stations.map((f, i): SweepPathFrame => {
      const r = led.directions[i]!
      return { origin: f.origin, t: f.t, r, s: cross(f.t, r) }
    })
    guide.report?.({
      stations: frames.length,
      nearestMm: Math.min(...led.distances),
      farthestMm: Math.max(...led.distances),
      deviationMm: led.deviation,
    })
    return { path: sampled, frames, sizes }
  }
}
function sharpestTurn(stations: SweepPathFrame[], directions: Vec3[], arc: number[]) {
  let at = 1
  for (let i = 1; i < directions.length; i++)
    if (dot(directions[i]!, directions[i - 1]!) < dot(directions[at]!, directions[at - 1]!)) at = i
  return { at: stations[at]!.origin, part: arc[at]! / arc.at(-1)! }
}

/**
 * Solid sweep tool along an arc, circle or spline path (C9). The profile is placed at every
 * sampled station by a rotation-minimizing frame and the stations are lofted: an open path
 * gets planar end caps, a closed path becomes a ring whose last station repeats the first
 * (any frame holonomy of a non-planar loop is spread evenly over the stations, so the seam
 * closes without a twist jump). The profile must lie in the plane normal to the path start.
 * `twistDegrees` turns the profile about the path in proportion to the distance travelled; a
 * closed path takes whole turns only, otherwise its ends would not meet. With a guide the
 * profile faces it instead, and `scaled` also makes the profile grow with the distance to it.
 */
export function buildSmoothSweepToolBrep(
  profile: NurbsCurve,
  path: NurbsCurve,
  ids: [string, string],
  toleranceMm = DEFAULT_SWEEP_PATH_TOLERANCE_MM,
  twistDegrees = 0,
  guide?: SweepGuide,
): NurbsBrep {
  const [profileId, pathId] = ids
  const p = path.degree
  const start = lift(evaluateNurbsCurvePoints(path, [path.knots[p] ?? 0])[0] ?? [])
  const pa = profile.knots[profile.degree] ?? 0,
    pb = profile.knots[profile.knots.length - 1 - profile.degree] ?? 1
  const samples = evaluateNurbsCurvePoints(
    profile,
    Array.from({ length: 64 }, (_, i) => pa + ((pb - pa) * i) / 64),
  ).map(lift)
  const profileRadius = Math.max(...samples.map(q => len(sub(q, start))))
  const twist = (twistDegrees * Math.PI) / 180
  const led = guide ? followGuide(path, profileRadius, pathId, toleranceMm, guide) : null
  const { points, closed, startTangent, endTangent } =
    led?.path ?? sampleSweepPath(path, profileRadius, [pathId], toleranceMm, twist)
  if (closed && Math.abs(twistDegrees / 360 - Math.round(twistDegrees / 360)) > 1e-9)
    throw new DirectInputError(
      'DIRECT_SWEEP_TURNS',
      'On a closed path the profile can only make whole turns: use a multiple of 360°.',
      'sweepTwist',
      [pathId],
    )
  const scale = Math.max(1, profileRadius)
  if (profile.controlPoints.some(q => Math.abs(dot(sub(lift(q), start), startTangent)) > 1e-6 * scale))
    throw new DirectInputError(
      'DIRECT_SURFACE_INPUTS',
      'The profile must lie in the plane normal to the path at its start.',
      undefined,
      [profileId, pathId],
    )
  const frames = led?.frames ?? pathFrames(points, closed, startTangent, endTangent, twist)
  const f0 = frames[0]!
  const place = (f: SweepPathFrame, size: number) =>
    transformCurve(profile, q => {
      const d = sub(q, f0.origin),
        x = dot(d, f0.r),
        y = dot(d, f0.s),
        z = dot(d, f0.t)
      return add(add(add(f.origin, f.r, x * size), f.s, y * size), f.t, z)
    })
  const base = transformCurve(profile, q => q)
  const sections = frames.map((f, i) => [
    [i === 0 || (closed && i === frames.length - 1) ? base : place(f, led?.sizes[i] ?? 1)],
  ])
  if (closed) return createPeriodicBrepSectionLoft(sections)
  return createRationalBrepSectionLoft(sections)
}
