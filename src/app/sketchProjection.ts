import { DirectInputError } from '../i18n/kernelErrors'
import { cross3, dot3, type Vec3 } from '../kernel/geometry/math3d'
import { authorBrepProfile, validateBrepProfile, type BrepProfile } from '../kernel/geometry/brepProfile'
import type { NurbsCurve } from '../kernel/nurbsCurve'
import { ellipseNurbsArc } from '../kernel/nurbsConstructors'
import { len, sub } from '../kernel/pathPlacementMath'
import type { DirectSketch, Point2 } from './directModeling'
import { sampleCurve, worldPoint, xyPlane, type AnalyticCurve, type SketchPlane } from './directSketchGeometry'
import { curvePoint, ellipseArcFromConjugate, isRound } from './sketchCurveGeometry'
import { retainedProfileDisplay } from './retainedSketchProfile'

/** Planes whose normals differ by less than this (sine of the angle) count as parallel. */
export const PROJECTION_PARALLEL_TOLERANCE = 1e-9
const MIN_SEGMENT_MM = 1e-6

export interface ProjectedSketch {
  points: Point2[]
  closed: boolean
  analytic?: AnalyticCurve
  /** Exact rational outline with its holes, for curves a sketch cannot keep as a circle or an arc. */
  retainedProfile?: BrepProfile
  /** Exact open rational curve in world space. An arc too flat for a sketch becomes a curve object. */
  curve?: NurbsCurve
  plane: SketchPlane
}

const copyPlane = (target: SketchPlane): SketchPlane => ({
  origin: [...target.origin] as Vec3,
  u: [...target.u] as Vec3,
  v: [...target.v] as Vec3,
})
const local = (p: Vec3, plane: SketchPlane): Point2 => {
  const d = sub(p, plane.origin)
  return [dot3(d, plane.u), dot3(d, plane.v)]
}
const refuseInput = (message: string) => new DirectInputError('DIRECT_SKETCH_PROJECTION_INPUT', message)
const notFinite = () => refuseInput('Projection is not finite.')
const collapsed = () => refuseInput('A projected segment collapses to a point.')

/**
 * Orthogonal projection of a sketch's edges onto `target` as a new sketch in target coordinates. Only exact
 * results are produced: polyline segments stay segments on any plane (a segment that collapses to a point is
 * refused), and circles and arcs from a plane parallel to the target stay what they are (an arc seen from the
 * opposite side keeps its geometry with the sweep reversed). On any other plane a circle becomes an exact rational
 * ellipse, and a profile of rational curves keeps its curves through their control points. An open arc on a
 * non-parallel plane becomes an arc of an ellipse, or its exact rational `curve` when a radius leaves the range of
 * a sketch.
 */
export function projectSketchToPlane(
  source: Pick<DirectSketch, 'points' | 'closed' | 'analytic' | 'plane' | 'retainedProfile' | 'editablePath'>,
  target: SketchPlane,
): ProjectedSketch {
  const from = source.plane ?? xyPlane()
  const nTarget = cross3(target.u, target.v),
    nSource = cross3(from.u, from.v)
  const plane = copyPlane(target)
  const curve = source.analytic
  const parallel = Math.hypot(...cross3(nSource, nTarget)) <= PROJECTION_PARALLEL_TOLERANCE
  const rounded = curve?.kind === 'circle' && !parallel
  if (source.retainedProfile || rounded) {
    const [center, radius] = rounded ? [curve.center, curve.radius] : [[0, 0], 1]
    const loops = rounded ? authorBrepProfile({ kind: 'circle', radius: 1 }).loops : source.retainedProfile!.loops
    if (Math.abs(dot3(nSource, nTarget)) <= PROJECTION_PARALLEL_TOLERANCE) throw refuseInput('The sketch is edge-on.')
    const place = ([x, y]: number[]) =>
      local(worldPoint([center[0]! + x! * radius, center[1]! + y! * radius], from), plane)
    return projectedProfile(
      loops.map(loop => loop.map(c => ({ ...c, controlPoints: c.controlPoints.map(place) }))),
      plane,
      source.retainedProfile?.toleranceMm,
    )
  }
  if (source.editablePath) throw refuseInput('Finish the path before projecting it.')
  if (curve) {
    const center = local(worldPoint(curve.center, from), plane)
    if (!parallel || !isRound(curve)) {
      if (Math.abs(dot3(nSource, nTarget)) <= PROJECTION_PARALLEL_TOLERANCE) throw refuseInput('The sketch is edge-on.')
      // The images of two conjugate radii of the source.
      const [p, q] = [0, 90].map(angle => {
        const end = local(worldPoint(curvePoint(curve, angle), from), plane)
        return [end[0] - center[0], end[1] - center[1]] as Point2
      })
      const analytic = ellipseArcFromConjugate(center, p!, q!, curve.start, curve.sweep)
      if (analytic.radiusB >= 0.01 && analytic.radiusA <= 1e6)
        return { points: sampleCurve(analytic), closed: false, analytic, plane }
      if (!isRound(curve)) throw collapsed()
      const flat = (v: Vec3) =>
        [0, 1, 2].map(k => (plane.u[k]! * dot3(v, plane.u) + plane.v[k]! * dot3(v, plane.v)) * curve.radius) as Vec3
      const arc = ellipseNurbsArc(worldPoint(center, plane), flat(from.u), flat(from.v), curve.start, curve.sweep)
      return { points: arc.controlPoints.map(p => local(p as Vec3, plane)), closed: false, curve: arc, plane }
    }
    const rad = (curve.start * Math.PI) / 180
    const dir: Vec3 = [0, 1, 2].map(k => Math.cos(rad) * from.u[k]! + Math.sin(rad) * from.v[k]!) as Vec3
    const start = (Math.atan2(dot3(dir, plane.v), dot3(dir, plane.u)) * 180) / Math.PI
    const flipped = dot3(nSource, nTarget) < 0
    const analytic: AnalyticCurve = {
      ...curve,
      center,
      start: curve.kind === 'circle' ? curve.start : start,
      sweep: flipped && curve.kind === 'arc' ? -curve.sweep : curve.sweep,
    }
    if (![center[0], center[1], analytic.start].every(Number.isFinite)) throw notFinite()
    return { points: sampleCurve(analytic), closed: source.closed === true, analytic, plane }
  }
  if (source.points.length < 2) throw refuseInput('A projected polyline needs at least two points.')
  const points = source.points.map(p => local(worldPoint(p, from), plane))
  if (!points.every(p => Number.isFinite(p[0]) && Number.isFinite(p[1]))) throw notFinite()
  const n = points.length
  for (let i = 0; i < (source.closed ? n : n - 1); i++) {
    const a = points[i]!,
      b = points[(i + 1) % n]!
    if (Math.hypot(b[0] - a[0], b[1] - a[1]) <= MIN_SEGMENT_MM) throw collapsed()
  }
  return { points, closed: source.closed === true, plane }
}

/** One closed sketch of all outlines. A projection may turn the outlines over, so they are oriented again. */
export function projectedProfile(loops: NurbsCurve[][], plane: SketchPlane, tolerance?: number): ProjectedSketch {
  if (!loops.flat().every(c => c.controlPoints.every(p => p.every(Number.isFinite)))) throw notFinite()
  const retainedProfile = validateBrepProfile(loops, 'even-odd', tolerance)
  return { points: retainedProfileDisplay(retainedProfile)[0]!, closed: true, retainedProfile, plane }
}

const refuseNotExact = (message: string) => new DirectInputError('DIRECT_SKETCH_PROJECTION_NOT_EXACT', message)
const notCircular = () => refuseNotExact('A face edge is neither a line nor a circular arc.')
const dist3 = (a: Vec3, b: Vec3) => len(sub(a, b))
const finite2 = (points: readonly Point2[]) => points.every(p => Number.isFinite(p[0]) && Number.isFinite(p[1]))

function closedPolyline(loop: readonly Vec3[], target: SketchPlane): ProjectedSketch {
  const points: Point2[] = []
  for (const p of loop) {
    const q = local([p[0], p[1], p[2]], target)
    const last = points.at(-1)
    if (!last || Math.hypot(q[0] - last[0], q[1] - last[1]) > MIN_SEGMENT_MM) points.push(q)
  }
  const first = points[0],
    last = points.at(-1)
  if (first && last && points.length > 1 && Math.hypot(first[0] - last[0], first[1] - last[1]) <= MIN_SEGMENT_MM)
    points.pop()
  if (points.length < 3) throw refuseInput('A projected face boundary collapses.')
  if (!finite2(points)) throw notFinite()
  return { points, closed: true, plane: copyPlane(target) }
}

function openPolyline(run: readonly Vec3[], target: SketchPlane): ProjectedSketch {
  const points = run.map(p => local([p[0], p[1], p[2]], target))
  if (!finite2(points)) throw notFinite()
  for (let i = 1; i < points.length; i++)
    if (Math.hypot(points[i]![0] - points[i - 1]![0], points[i]![1] - points[i - 1]![1]) <= MIN_SEGMENT_MM)
      throw collapsed()
  return { points, closed: false, plane: copyPlane(target) }
}

/**
 * Projects the boundary loops of a planar face of a polyhedral (mesh-only) body onto `target`. Mesh edges are
 * straight lines, so each loop projects exactly to a closed polyline on any plane; a loop that collapses (the face
 * seen edge-on) is refused with `DIRECT_SKETCH_PROJECTION_INPUT`.
 */
export function projectPolygonFaceToPlane(loops: readonly (readonly Vec3[])[], target: SketchPlane): ProjectedSketch[] {
  if (!loops.length) throw refuseInput('The face has no boundary to project.')
  return loops.map(loop => closedPolyline(loop, target))
}

/** Rational B-spline edge curve (the subset of `NurbsCurve` used for classification). */
export interface ProjectionEdgeCurve {
  degree: number
  knots: number[]
  controlPoints: number[][]
  weights: number[]
  periodic?: boolean
}

/** Rational B-spline point by Cox-de Boor, enough to certify edge shapes. */
function evaluate(curve: ProjectionEdgeCurve, u: number): Vec3 {
  const { degree: p, knots, controlPoints, weights } = curve
  const n = controlPoints.length
  let span = p
  while (span < n - 1 && u >= knots[span + 1]!) span++
  const left: number[] = [],
    right: number[] = [],
    basis = [1]
  for (let j = 1; j <= p; j++) {
    left[j] = u - knots[span + 1 - j]!
    right[j] = knots[span + j]! - u
    let saved = 0
    for (let r = 0; r < j; r++) {
      const temp = basis[r]! / (right[r + 1]! + left[j - r]!)
      basis[r] = saved + right[r + 1]! * temp
      saved = left[j - r]! * temp
    }
    basis[j] = saved
  }
  const out = [0, 0, 0, 0]
  for (let i = 0; i <= p; i++) {
    const k = span - p + i,
      w = weights[k]! * basis[i]!
    for (let d = 0; d < 3; d++) out[d]! += controlPoints[k]![d]! * w
    out[3]! += w
  }
  return [out[0]! / out[3]!, out[1]! / out[3]!, out[2]! / out[3]!]
}

type EdgePiece = { kind: 'line'; from: Vec3; to: Vec3 } | { kind: 'arc'; samples: Vec3[] }

/**
 * Classifies one edge curve as straight pieces (degree 1, or every control point on the chord) or a candidate
 * circular arc (degree 2 rational). The arc is certified later: each rational quadratic span is a conic, and a conic
 * through five points of a circle is that circle, so seven checked points per span prove it. Anything else is not
 * exact.
 */
function edgePieces(curve: ProjectionEdgeCurve, from: Vec3, to: Vec3, tolerance: number): EdgePiece[] {
  const { degree, knots, controlPoints, weights } = curve
  const n = controlPoints.length
  if (
    !Number.isInteger(degree) ||
    degree < 1 ||
    n <= degree ||
    knots.length !== n + degree + 1 ||
    weights.length !== n ||
    !weights.every(w => w > 0) ||
    !controlPoints.every(c => c.length >= 3 && c.slice(0, 3).every(Number.isFinite))
  )
    throw refuseNotExact('A face edge is not a supported curve.')
  const cps = controlPoints.map(c => [c[0]!, c[1]!, c[2]!] as Vec3)
  if (degree === 1) {
    const pts = [from, ...cps.slice(1, -1), to]
    return pts.slice(1).map((q, i) => ({ kind: 'line' as const, from: pts[i]!, to: q }))
  }
  const chord = sub(to, from),
    chordLen = len(chord)
  if (
    chordLen > tolerance &&
    cps.every(c => {
      const d = sub(c, from)
      const t = dot3(d, chord) / chordLen
      return len(cross3(d, chord)) / chordLen <= tolerance && t >= -tolerance && t <= chordLen + tolerance
    })
  )
    return [{ kind: 'line', from, to }]
  if (degree !== 2) throw notCircular()
  const lo = knots[degree]!,
    hi = knots[n]!
  const breaks = [...new Set(knots.filter(k => k >= lo && k <= hi))].sort((a, b) => a - b)
  const samples: Vec3[] = [from]
  for (let i = 0; i + 1 < breaks.length; i++)
    for (let j = 1; j <= 6; j++) samples.push(evaluate(curve, breaks[i]! + ((breaks[i + 1]! - breaks[i]!) * j) / 6))
  if (samples.length < 7) throw notCircular()
  // The evaluated end must agree with the topological vertex before the vertex replaces it.
  if (dist3(samples.at(-1)!, to) > tolerance * Math.max(1, chordLen))
    throw refuseInput('A face edge misses its vertex.')
  samples[samples.length - 1] = to
  return [{ kind: 'arc', samples }]
}

function circleThrough(a: Vec3, b: Vec3, c: Vec3): { center: Vec3; radius: number; normal: Vec3 } | null {
  const ab = sub(b, a),
    ac = sub(c, a),
    normal = cross3(ab, ac),
    nn = dot3(normal, normal)
  if (!(nn > 1e-24)) return null
  const t1 = cross3(normal, ab),
    t2 = cross3(ac, normal)
  const k1 = dot3(ac, ac) / (2 * nn),
    k2 = dot3(ab, ab) / (2 * nn)
  const center: Vec3 = [0, 1, 2].map(i => a[i]! + t1[i]! * k1 + t2[i]! * k2) as Vec3
  return { center, radius: dist3(center, a), normal }
}

function projectArc(samples: readonly Vec3[], target: SketchPlane, tolerance: number): ProjectedSketch {
  const first = samples[0]!,
    last = samples.at(-1)!
  const closed = dist3(first, last) <= tolerance
  const mid = samples[Math.floor(samples.length / 2)]!
  const circle = closed
    ? circleThrough(first, samples[Math.floor(samples.length / 3)]!, samples[Math.floor((2 * samples.length) / 3)]!)
    : circleThrough(first, mid, last)
  if (!circle) throw notCircular()
  const scale = Math.max(1, circle.radius),
    nLen = len(circle.normal)
  for (const p of samples)
    if (
      Math.abs(dist3(p, circle.center) - circle.radius) > tolerance * scale ||
      Math.abs(dot3(sub(p, circle.center), circle.normal)) / nLen > tolerance * scale
    )
      throw notCircular()
  const center = local(circle.center, target)
  const angle = (p: Vec3) => {
    const q = local(p, target)
    return (Math.atan2(q[1] - center[1], q[0] - center[0]) * 180) / Math.PI
  }
  let analytic: AnalyticCurve
  if (closed) analytic = { kind: 'circle', center, radius: circle.radius, start: 0, sweep: 360 }
  else {
    const start = angle(first),
      ccw = (a: number) => (((a - start) % 360) + 360) % 360
    const end = ccw(angle(last)),
      through = ccw(angle(mid))
    analytic = { kind: 'arc', center, radius: circle.radius, start, sweep: through < end ? end : end - 360 }
  }
  if (!(circle.radius >= 0.01) || !finite2([center])) throw refuseInput('A projected arc is degenerate.')
  return { points: sampleCurve(analytic), closed, analytic, plane: copyPlane(target) }
}

/** The B-rep topology a face projection reads (a structural subset of `NurbsBrep`). */
export interface ProjectionBrep {
  vertices: { point: [number, number, number] }[]
  edges: { vertices: [number, number]; curve: ProjectionEdgeCurve }[]
  loops: { coedges: { edge: number; reversed: boolean }[] }[]
  faces: { outer: number; holes: number[] }[]
}

/**
 * Projects the edges of planar B-rep face `face` onto `target`. Line edges project exactly on any plane and are
 * joined into polylines (a loop of lines becomes a closed polyline); a circular-arc edge of a face parallel to the
 * target becomes its own arc or circle sketch. A face with any other curve, or with arcs on another plane, becomes
 * one sketch of exact rational outlines. A non-planar face is refused with `DIRECT_SKETCH_PROJECTION_NOT_EXACT`.
 */
export function projectBrepFaceToPlane(
  brep: ProjectionBrep,
  face: number,
  target: SketchPlane,
  tolerance = 1e-7,
): ProjectedSketch[] {
  try {
    return projectSimpleFace(brep, face, target, tolerance)
  } catch (error) {
    if (!(error instanceof DirectInputError) || error.code !== 'DIRECT_SKETCH_PROJECTION_NOT_EXACT') throw error
    return [projectCurvedFace(brep, face, target, tolerance)]
  }
}

/** The projection of a rational curve is the curve of its projected control points. */
function projectCurvedFace(
  brep: ProjectionBrep,
  face: number,
  target: SketchPlane,
  tolerance: number,
): ProjectedSketch {
  const f = brep.faces[face]!
  const wires = [f.outer, ...f.holes].map(i =>
    brep.loops[i]!.coedges.map(({ edge, reversed }) => {
      const { curve, vertices } = brep.edges[edge]!
      const points = curve.controlPoints.map(p => [p[0]!, p[1]!, p[2]!] as Vec3)
      const ends = vertices.map(v => brep.vertices[v]!.point)
      if (curve.periodic || dist3(points[0]!, ends[0]!) > tolerance || dist3(points.at(-1)!, ends[1]!) > tolerance)
        throw refuseNotExact('A face edge does not run between its vertices.')
      points[0] = ends[0]!
      points[points.length - 1] = ends[1]!
      const { degree, knots, weights } = curve
      if (!reversed) return { degree, knots, weights, points }
      const sum = knots[0]! + knots.at(-1)!
      return {
        degree,
        knots: knots.map(k => sum - k).reverse(),
        weights: [...weights].reverse(),
        points: points.reverse(),
      }
    }),
  )
  // Control points on a plane keep their curves there.
  const hull = wires.flat().flatMap(c => c.points),
    p0 = hull[0]!
  const far = hull.reduce((best, p) => (dist3(p, p0) > dist3(best, p0) ? p : best), p0)
  const normal = hull
    .map(p => cross3(sub(far, p0), sub(p, p0)))
    .reduce((best, n) => (Math.hypot(...n) > Math.hypot(...best) ? n : best))
  const size = Math.hypot(...normal)
  if (!(size > 1e-18) || hull.some(p => Math.abs(dot3(sub(p, p0), normal)) / size > tolerance))
    throw refuseNotExact('The selected face is not planar.')
  if (Math.abs(dot3(normal, cross3(target.u, target.v))) <= PROJECTION_PARALLEL_TOLERANCE * size)
    throw refuseInput('The selected face is edge-on.')
  return projectedProfile(
    wires.map(wire => wire.map(({ points, ...c }) => ({ ...c, controlPoints: points.map(p => local(p, target)) }))),
    copyPlane(target),
    tolerance,
  )
}

function projectSimpleFace(
  brep: ProjectionBrep,
  face: number,
  target: SketchPlane,
  tolerance: number,
): ProjectedSketch[] {
  const f = brep.faces[face]
  if (!f) throw refuseInput('The selected face is unavailable.')
  const all = [f.outer, ...f.holes].map(i => brep.loops[i])
  const facePoints: Vec3[] = []
  const loops = all.map(loop => {
    if (!loop?.coedges.length) throw refuseInput('The selected face has an empty loop.')
    return loop.coedges.flatMap(ce => {
      const e = brep.edges[ce.edge]
      if (!e) throw refuseInput('A face edge is unavailable.')
      const va = brep.vertices[e.vertices[0]]?.point,
        vb = brep.vertices[e.vertices[1]]?.point
      if (!va || !vb) throw refuseInput('A face vertex is unavailable.')
      const pieces = edgePieces(e.curve, [...va] as Vec3, [...vb] as Vec3, tolerance)
      for (const piece of pieces) facePoints.push(...(piece.kind === 'line' ? [piece.from, piece.to] : piece.samples))
      if (!ce.reversed) return pieces
      return pieces
        .reverse()
        .map(piece =>
          piece.kind === 'line'
            ? { kind: 'line' as const, from: piece.to, to: piece.from }
            : { kind: 'arc' as const, samples: [...piece.samples].reverse() },
        )
    })
  })
  // The face must be planar: every boundary point lies on the plane through the most spread boundary points.
  const p0 = facePoints[0]!
  const far = facePoints.reduce((best, p) => (dist3(p, p0) > dist3(best, p0) ? p : best), p0)
  let normal: Vec3 = [0, 0, 0]
  for (const p of facePoints) {
    const n = cross3(sub(far, p0), sub(p, p0))
    if (len(n) > len(normal)) normal = n
  }
  const nLen = len(normal)
  if (!(nLen > 1e-18)) throw refuseInput('The selected face is degenerate.')
  if (facePoints.some(p => Math.abs(dot3(sub(p, p0), normal)) / nLen > tolerance))
    throw refuseNotExact('The selected face is not planar.')
  const m = cross3(target.u, target.v)
  const isParallel = len(cross3(normal, m)) <= PROJECTION_PARALLEL_TOLERANCE * nLen * len(m)
  const out: ProjectedSketch[] = []
  for (const loop of loops) {
    const onlyLines = loop.every(piece => piece.kind === 'line')
    let run: Vec3[] = []
    const flush = () => {
      if (run.length >= 2) out.push(onlyLines ? closedPolyline(run, target) : openPolyline(run, target))
      run = []
    }
    for (const piece of loop) {
      if (piece.kind === 'line') {
        if (!run.length) run.push(piece.from)
        run.push(piece.to)
        continue
      }
      flush()
      if (!isParallel)
        throw refuseNotExact(
          'A circular face edge on a non-parallel plane projects to an ellipse; refusing an approximation.',
        )
      out.push(projectArc(piece.samples, target, tolerance))
    }
    flush()
  }
  return out
}
