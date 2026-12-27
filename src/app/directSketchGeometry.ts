import { sampleSketchCurve, sampleSlot } from '../forma/paletteKernel.mjs'
import { transformRetainedSketch, offsetRetainedSketch, requirePolylineSketch } from './retainedSketchProfile'
import { callGeometryRust } from '../kernel/geometry/kernel'
import {
  remapSketchConstraints,
  resolveEditedSketchConstraints,
  type RemappedSketchConstraints,
} from './sketchConstraints'
import { dimensionSolverExtras, type SketchDimension } from './directDimensions'
import type { DirectSketch, Point2 } from './directModeling'
import type { SketchCurveConstraint } from './sketchCurveConstraints'
import { dot3, cross3, unit3, type Vec3 } from '../kernel/geometry/math3d'
export { dot3, cross3, unit3, type Vec3 }
export interface SketchPlane {
  origin: Vec3
  u: Vec3
  v: Vec3
}
export interface RoundCurve {
  kind: 'circle' | 'arc'
  center: Point2
  radius: number
  start: number
  sweep: number
}
/** Open arc of an ellipse. `start` and `sweep` count the ellipse parameter from the end of the first radius. */
export interface EllipseArcCurve {
  kind: 'ellipse-arc'
  center: Point2
  radiusA: number
  radiusB: number
  /** Degrees from the local U axis to the first radius. */
  rotation: number
  start: number
  sweep: number
}
export type AnalyticCurve = RoundCurve | EllipseArcCurve
export const xyPlane = (): SketchPlane => ({ origin: [0, 0, 0], u: [1, 0, 0], v: [0, 1, 0] })
export function worldPoint(p: number[], plane: SketchPlane = xyPlane()): Vec3 {
  if (!Array.isArray(p) || (p.length !== 2 && p.length !== 3)) {
    throw new Error('Sketch placement requires 2D or 3D points.')
  }
  const o = plane.origin,
    u = plane.u,
    v = plane.v
  const nx = u[1] * v[2] - u[2] * v[1]
  const ny = u[2] * v[0] - u[0] * v[2]
  const nz = u[0] * v[1] - u[1] * v[0]
  const x = p[0]!,
    y = p[1]!,
    z = p.length === 3 ? p[2]! : 0
  if (
    !Number.isFinite(o[0]) ||
    !Number.isFinite(o[1]) ||
    !Number.isFinite(o[2]) ||
    !Number.isFinite(u[0]) ||
    !Number.isFinite(u[1]) ||
    !Number.isFinite(u[2]) ||
    !Number.isFinite(v[0]) ||
    !Number.isFinite(v[1]) ||
    !Number.isFinite(v[2]) ||
    !Number.isFinite(nx) ||
    !Number.isFinite(ny) ||
    !Number.isFinite(nz) ||
    !Number.isFinite(x) ||
    !Number.isFinite(y) ||
    !Number.isFinite(z)
  ) {
    throw new Error('Sketch geometry exceeds finite numeric range.')
  }
  const wx = o[0] + x * u[0] + y * v[0] + z * nx
  const wy = o[1] + x * u[1] + y * v[1] + z * ny
  const wz = o[2] + x * u[2] + y * v[2] + z * nz
  if (!Number.isFinite(wx) || !Number.isFinite(wy) || !Number.isFinite(wz)) {
    throw new Error('Sketch geometry exceeds finite numeric range.')
  }
  return [wx, wy, wz]
}

export function worldPoints(points: number[][], plane: SketchPlane = xyPlane()): Vec3[] {
  if (points.length > 300000) throw new Error('Sketch placement point budget exceeded.')
  const o = plane.origin,
    u = plane.u,
    v = plane.v
  const nx = u[1] * v[2] - u[2] * v[1]
  const ny = u[2] * v[0] - u[0] * v[2]
  const nz = u[0] * v[1] - u[1] * v[0]
  if (
    !Number.isFinite(o[0]) ||
    !Number.isFinite(o[1]) ||
    !Number.isFinite(o[2]) ||
    !Number.isFinite(u[0]) ||
    !Number.isFinite(u[1]) ||
    !Number.isFinite(u[2]) ||
    !Number.isFinite(v[0]) ||
    !Number.isFinite(v[1]) ||
    !Number.isFinite(v[2]) ||
    !Number.isFinite(nx) ||
    !Number.isFinite(ny) ||
    !Number.isFinite(nz)
  ) {
    throw new Error('Sketch geometry exceeds finite numeric range.')
  }
  const out = new Array<Vec3>(points.length)
  for (let i = 0; i < points.length; i++) {
    const p = points[i]
    if (!Array.isArray(p) || (p.length !== 2 && p.length !== 3)) {
      throw new Error('Sketch placement requires 2D or 3D points.')
    }
    const x = p[0]!,
      y = p[1]!,
      z = p.length === 3 ? p[2]! : 0
    if (!Number.isFinite(x) || !Number.isFinite(y) || !Number.isFinite(z)) {
      throw new Error('Sketch geometry exceeds finite numeric range.')
    }
    const wx = o[0] + x * u[0] + y * v[0] + z * nx
    const wy = o[1] + x * u[1] + y * v[1] + z * ny
    const wz = o[2] + x * u[2] + y * v[2] + z * nz
    if (!Number.isFinite(wx) || !Number.isFinite(wy) || !Number.isFinite(wz)) {
      throw new Error('Sketch geometry exceeds finite numeric range.')
    }
    out[i] = [wx, wy, wz]
  }
  return out
}

export function sampleCurve(c: AnalyticCurve): Point2[] {
  return c.kind === 'ellipse-arc' ? callGeometryRust('cad_sample_curve', { curve: c }) : sampleSketchCurve(c)
}

export function bakeSketch(s: DirectSketch): DirectSketch {
  requirePolylineSketch(s)
  const next = structuredClone(s)
  delete next.analytic
  return next
}

export function transformSketch(
  s: DirectSketch,
  delta: Point2,
  angle: number,
  scale: number,
  pivot?: Point2,
): DirectSketch {
  if (s.editablePath) requirePolylineSketch(s)
  if (s.retainedProfile) return transformRetainedSketch(s, delta, angle, scale, pivot)
  const geometry = callGeometryRust<{ points: Point2[]; analytic?: AnalyticCurve }>('cad_transform_sketch', {
    sketch: { points: s.points, ...(s.analytic ? { analytic: s.analytic } : {}) },
    delta,
    angle,
    scale,
    ...(pivot ? { pivot } : {}),
  })
  const next = structuredClone(s)
  next.points = geometry.points
  if (geometry.analytic) next.analytic = geometry.analytic
  return next
}

export function validateSimpleSketch(points: Point2[], closed = true) {
  callGeometryRust('cad_validate_sketch', { points, closed })
}

export function offsetSketch(s: DirectSketch, distance: number): DirectSketch {
  if (s.editablePath) requirePolylineSketch(s)
  if (s.retainedProfile) return offsetRetainedSketch(s, distance)
  return carrySketchConstraints(s, callGeometryRust<DirectSketch>('cad_offset_sketch', { sketch: s, distance }))
}

/**
 * Keeps persistent constraints valid across a geometry edit: same point count re-solves them with the
 * moved points held and the sketch's dimensions held at their values before the edit; a changed point
 * count remaps them by surviving points and drops the rest. When every point moved (offset) the held
 * dimensions would undo the edit, so a dimensioned sketch is refused instead.
 */
export function carrySketchConstraints(before: DirectSketch, after: DirectSketch): DirectSketch {
  if (!before.constraints?.length) return after
  if (after.points.length === before.points.length) {
    if (!before.dimensions?.length) return resolveEditedSketchConstraints(before, after)
    if (after.points.every((p, i) => p[0] !== before.points[i]![0] || p[1] !== before.points[i]![1]))
      throw Error(
        'This edit moves every point of a sketch with dimensions and constraints; remove the dimensions first.',
      )
    return resolveEditedSketchConstraints(before, after, dimensionSolverExtras(before))
  }
  return remapSketchConstraints(before, [after]).sketches[0]!
}

/** Trim a clicked segment between intersections, retaining remaining chains. */
export function trimSketch(s: DirectSketch, edge: number, at: number, boundaries: DirectSketch[]): DirectSketch[] {
  return trimSketchConstraints(s, edge, at, boundaries).sketches
}

/** Trim that also reports the persistent constraints it dropped, so the caller can tell the user. */
export function trimSketchConstraints(
  s: DirectSketch,
  edge: number,
  at: number,
  boundaries: DirectSketch[],
): RemappedSketchConstraints<DirectSketch> & {
  droppedCurve: SketchCurveConstraint[]
  droppedDimensions: SketchDimension[]
} {
  requirePolylineSketch(s)
  boundaries.forEach(requirePolylineSketch)
  // Trim renumbers points: constraints follow surviving points and the rest are dropped.
  const remapped = remapSketchConstraints(
    s,
    callGeometryRust<DirectSketch[]>('cad_trim_sketch', { sketch: s, edge, at, boundaries }),
  )
  // Coincident vertices of the trimmed polyline follow the same surviving points.
  const droppedCurve: SketchCurveConstraint[] = []
  const carried = remapped.sketches.map(piece => {
    const next = { ...piece }
    delete next.curveConstraints
    delete next.dimensions
    return next
  })
  // Dimensions are measured, not stored values: a dimension whose points all survive (same coordinates,
  // exactly one match) in one piece keeps measuring the same distance or angle there; the rest are dropped.
  const droppedDimensions: SketchDimension[] = []
  for (const d of s.dimensions ?? []) {
    const ends = 'b' in d ? ('c' in d ? [d.a, d.b, d.c] : [d.a, d.b]) : []
    const hit = ends.length
      ? carried.flatMap(piece => {
          const to = ends.map(k => {
            const p = s.points[k]
            const at = p ? piece.points.flatMap((q, j) => (q[0] === p[0] && q[1] === p[1] ? [j] : [])) : []
            return at.length === 1 ? at[0]! : -1
          })
          return to.every(k => k >= 0) ? [{ piece, to }] : []
        })[0]
      : undefined
    if (!hit) {
      droppedDimensions.push(d)
      continue
    }
    const [a, b, c] = hit.to as [number, number, number]
    const moved = ('c' in d ? { ...d, a, b, c } : { ...d, a, b }) as SketchDimension
    hit.piece.dimensions = [...(hit.piece.dimensions ?? []), moved]
  }
  for (const c of s.curveConstraints ?? []) {
    const p = c.kind === 'coincident' ? s.points[c.point] : undefined
    const hit =
      c.kind === 'coincident' && p
        ? carried.flatMap(piece => {
            const at = piece.points.flatMap((q, j) => (q[0] === p[0] && q[1] === p[1] ? [j] : []))
            return at.length === 1 ? [{ piece, point: at[0]! }] : []
          })[0]
        : undefined
    if (c.kind !== 'coincident' || !hit) {
      droppedCurve.push(c)
      continue
    }
    hit.piece.curveConstraints = [...(hit.piece.curveConstraints ?? []), { ...c, point: hit.point }]
  }
  return { ...remapped, sketches: carried, droppedCurve, droppedDimensions }
}

export function extendSketch(s: DirectSketch, end: 'start' | 'end', boundaries: DirectSketch[]): DirectSketch {
  requirePolylineSketch(s)
  boundaries.forEach(requirePolylineSketch)
  // The extended endpoint is held while the other points satisfy the persistent constraints again.
  return carrySketchConstraints(s, callGeometryRust<DirectSketch>('cad_extend_sketch', { sketch: s, end, boundaries }))
}

/** Tessellated closed slot; width is the full end-cap diameter. */
export function slotSketch(a: Point2, b: Point2, width: number): Point2[] {
  return sampleSlot(a, b, width)
}
