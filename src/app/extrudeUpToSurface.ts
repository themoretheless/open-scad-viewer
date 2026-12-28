import { DirectInputError } from '../i18n/kernelErrors'
import type { DirectBody } from './directModeling'
import { cross3, type SketchPlane } from './directSketchGeometry'
import { booleanNurbsBrep, type NurbsBrep } from '../kernel/geometry/brep'
import { closestPointOnNurbsCurve, evaluateNurbsCurvePoints } from '../kernel/nurbsCurve'
import { callGeometryRust } from '../kernel/geometry/kernel'

/** Distance to the profile plane at which a corner counts as lying on it. */
const NEAR = 1e-5

/** Height of a point over the shifted profile plane. */
const heightOver = (plane: SketchPlane, offset: number) => {
  const normal = cross3(plane.u, plane.v)
  return (point: ArrayLike<number>, at = 0) =>
    normal.reduce((sum, n, k) => sum + n * (point[at + k]! - plane.origin[k]!), 0) - offset
}

/**
 * Signed height of the far side of a body on one side of the profile plane: over it for a positive `side`, under it for
 * a negative one, over it when the body has anything there for zero.
 */
export function surfaceReach(plane: SketchPlane, offset: number, body: Pick<DirectBody, 'id' | 'mesh'>, side: number) {
  const height = heightOver(plane, offset),
    { positions } = body.mesh
  let low = 0,
    high = 0
  for (let i = 0; i + 2 < positions.length; i += 3) {
    const h = height(positions, i)
    low = Math.min(low, h)
    high = Math.max(high, h)
  }
  const far = side < 0 || (!side && high < NEAR) ? low : high
  if (side && Math.abs(far) < NEAR)
    throw new DirectInputError('DIRECT_UP_TO_SURFACE', 'The body lies on the other side of the profile.', undefined, [
      body.id,
    ])
  if (Math.abs(far) < NEAR)
    throw new DirectInputError('DIRECT_EXTRUDE_HEIGHT', 'Extrusion height must be finite and nonzero.', 'height')
  return far
}

/** On which side of the shifted profile plane a triangle of a body lies. */
export function triangleSide(plane: SketchPlane, offset: number, body: Pick<DirectBody, 'mesh'>, triangle: number) {
  const height = heightOver(plane, offset),
    { positions, indices } = body.mesh
  return Math.sign([0, 1, 2].reduce((sum, k) => sum + height(positions, indices[triangle * 3 + k]! * 3), 0))
}

/** The bodies of a solid one by one. */
function separated(model: NurbsBrep): NurbsBrep[] {
  if (model.bodies.length < 2) return model.bodies.length ? [model] : []
  return callGeometryRust<{ models: NurbsBrep[] }>('brep_extract_body', {
    model,
    bodyIndices: model.bodies.map((_, i) => i),
  }).models
}

/**
 * C9: a profile extruded until it meets the surface of a body, which shapes its end. The profile goes through the
 * whole body, the body is cut away, and the pieces that stand on the profile plane stay. `far` is the signed height of
 * the far side of the body, `extrude` builds the profile of a given height.
 */
export function extrudeUpToSurface(
  body: DirectBody,
  plane: SketchPlane,
  offset: number,
  far: number,
  extrude: (height: number) => NurbsBrep,
): NurbsBrep {
  if (!body.brep) throw new DirectInputError('DIRECT_TARGET_BODY', 'Select a target body.')
  const height = far + Math.sign(far) * (1 + 0.01 * Math.abs(far))
  const tool = extrude(height)
  const models = separated(booleanNurbsBrep(tool, body.brep, 'difference'))
  const over = heightOver(plane, offset)
  const onPlane = (model: NurbsBrep) =>
    model.vertices.map(({ point }) => point).filter(point => Math.abs(over(point)) < NEAR)
  const refuse = (reason: string) => new DirectInputError('DIRECT_UP_TO_SURFACE', reason, undefined, [body.id])
  const pieces = models.filter(piece => {
    const heights = piece.vertices.map(({ point }) => over(point))
    if (!heights.some(h => Math.abs(h) < NEAR)) return false
    if (heights.some(h => Math.abs(h - height) < NEAR)) throw refuse('The body does not cover the whole profile.')
    return true
  })
  // The start outline has to stay: a body that cuts the profile plane leaves an edge of its own there, or takes a whole
  // outline away.
  const outline = (model: NurbsBrep) =>
    model.edges.filter(
      ({ curve, degenerate }) => !degenerate && curve.controlPoints.every(p => Math.abs(over(p)) < NEAR),
    )
  const before = outline(tool)
  const known = (p: readonly number[]) =>
    before.some(({ curve }) => closestPointOnNurbsCurve(curve, [p[0]!, p[1]!, p[2]!]).distance < NEAR)
  const kept = pieces.flatMap(outline).every(({ curve }) => {
    const low = curve.knots[curve.degree]!,
      high = curve.knots[curve.controlPoints.length]!
    return evaluateNurbsCurvePoints(
      curve,
      [0.03, 0.21, 0.38, 0.5, 0.67, 0.83, 0.96].map(s => low + s * (high - low)),
    ).every(known)
  })
  const near = (all: readonly number[][], p: readonly number[]) =>
    all.some(q => Math.hypot(...q.map((x, k) => x - p[k]!)) < NEAR)
  const after = pieces.flatMap(onPlane)
  if (!kept || !separated(tool).every(part => onPlane(part).some(p => near(after, p))))
    throw refuse('The body crosses the profile plane inside the profile.')
  return pieces.reduce((all, piece) => booleanNurbsBrep(all, piece, 'union'))
}
