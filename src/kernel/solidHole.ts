import type { DirectBody, Point2 } from '../app/directModeling'
import { solidTopology } from '../app/directSolidTools'
import { cross3, type Vec3 } from '../app/directSketchGeometry'
import { DirectInputError } from '../i18n/kernelErrors'
import { tessellateNurbsBrep, type NurbsBrep } from './geometry/brep'
import { callGeometryRust } from './geometry/kernel'
import { prepareSolidFaceSketch } from './solidFaceSketch'
import { HOLE_DEFAULTS, type SolidHoleOptions } from './solidHoleOptions'

const DISPLAY_SEGMENTS = 12
/** A through tool ends past the far side, so that it never stops on a face of the body. */
const THROUGH_MARGIN_MM = 1

const dot = (a: readonly number[], b: readonly number[]) => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!

function distanceToSegment([x, y]: Point2, a: Point2, b: Point2) {
  const dx = b[0] - a[0],
    dy = b[1] - a[1],
    length = dx * dx + dy * dy
  const t = length ? Math.min(1, Math.max(0, ((x - a[0]) * dx + (y - a[1]) * dy) / length)) : 0
  return Math.hypot(x - a[0] - t * dx, y - a[1] - t * dy)
}

/** The whole mouth lies on the face: its centre is inside and no boundary is closer than the radius. */
export function mouthFitsFace(outline: readonly Point2[][], center: Point2, radius: number) {
  let inside = false
  for (const loop of outline)
    for (let i = 0; i < loop.length; i++) {
      const a = loop[i]!,
        b = loop[(i + 1) % loop.length]!
      if (distanceToSegment(center, a, b) < radius) return false
      if (a[1] > center[1] !== b[1] > center[1]) {
        const x = a[0] + ((center[1] - a[1]) / (b[1] - a[1])) * (b[0] - a[0])
        if (x > center[0]) inside = !inside
      }
    }
  return inside
}

/**
 * Axes of the hole offsets. They depend on the normal alone: the sketch plane of a face turns
 * when a cut renumbers its boundary, and the same offset would then point elsewhere.
 * A level face gets the model X axis, any other face the horizontal one; v completes the frame.
 */
export function holeAxes(normal: Vec3): [u: Vec3, v: Vec3] {
  const level = Math.abs(normal[2]) > 1 - 1e-9
  const raw: Vec3 = level
    ? [1 - normal[0] ** 2, -normal[0] * normal[1], -normal[0] * normal[2]]
    : [-normal[1], normal[0], 0]
  const length = Math.hypot(...raw)
  const u = raw.map(x => x / length) as Vec3
  return [u, cross3(normal, u)]
}

const headField = (o: SolidHoleOptions) => (o.holeKind === 'counterbore' ? 'holeHeadDepth' : 'holeHeadDiameter')

/** Height of a cone that spans `width` on each side of its axis. */
const coneHeight = (width: number, angle: number) => width / Math.tan((angle * Math.PI) / 360)

/** Depth of the counterbore or the countersink, zero without a head. */
function headDepthOf(o: SolidHoleOptions) {
  if (o.holeKind === 'simple') return 0
  return o.holeKind === 'counterbore'
    ? o.holeHeadDepth
    : coneHeight((o.holeHeadDiameter - o.holeDiameter) / 2, o.holeHeadAngle)
}

function checkSizes(o: SolidHoleOptions) {
  const angle = (value: number, field: string, most: number) => {
    if (!(value >= 30 && value <= most))
      throw new DirectInputError('DIRECT_HOLE_ANGLE', 'The cone angle is out of range.', field)
  }
  const positive = (value: number, field: string) => {
    if (!(Number.isFinite(value) && value > 0))
      throw new DirectInputError('DIRECT_HOLE_SIZE', 'Hole sizes must be positive.', field)
  }
  positive(o.holeDiameter, 'holeDiameter')
  if (!o.holeThrough) positive(o.holeDepth, 'holeDepth')
  if (!o.holeThrough) angle(o.holePointAngle, 'holePointAngle', 180)
  if (o.holeKind === 'simple') return
  positive(o.holeHeadDiameter, 'holeHeadDiameter')
  if (o.holeKind === 'counterbore') positive(o.holeHeadDepth, 'holeHeadDepth')
  else angle(o.holeHeadAngle, 'holeHeadAngle', 150)
  if (o.holeHeadDiameter <= o.holeDiameter)
    throw new DirectInputError('DIRECT_HOLE_HEAD', 'The head must be wider than the hole.', 'holeHeadDiameter')
  if (!o.holeThrough && headDepthOf(o) >= o.holeDepth)
    throw new DirectInputError('DIRECT_HOLE_HEAD', 'The head must be shallower than the hole.', headField(o))
}

/** Drill a plain, counterbored or countersunk hole into a planar B-rep face, along its inward normal. */
export function drillSolidHole(body: DirectBody, face: number, options: Partial<SolidHoleOptions>): DirectBody {
  if (!body.brep) throw new DirectInputError('DIRECT_HOLE_BODY', 'A hole needs a B-rep body.', undefined, [body.id])
  const o = { ...HOLE_DEFAULTS, ...options }
  checkSizes(o)
  const { plane, outline } = prepareSolidFaceSketch(body, face)
  const normal = solidTopology(body.mesh).faces[face]!.normal as Vec3,
    [u, v] = holeAxes(normal)
  const loops = outline.map(loop =>
    loop.map(([a, b]): Point2 => {
      const fromOrigin = plane.u.map((x, i) => x * a + plane.v[i]! * b)
      return [dot(fromOrigin, u), dot(fromOrigin, v)]
    }),
  )
  const points = loops.flat(),
    middle = (axis: 0 | 1) => {
      const values = points.map(p => p[axis])
      return (Math.min(...values) + Math.max(...values)) / 2
    }
  const center: Point2 = [middle(0) + o.holeX, middle(1) + o.holeY]
  const headed = o.holeKind !== 'simple',
    headDepth = headDepthOf(o)
  if (!mouthFitsFace(loops, center, (headed ? o.holeHeadDiameter : o.holeDiameter) / 2))
    throw new DirectInputError('DIRECT_HOLE_POSITION', 'The hole must lie on the selected face.', 'holeX')
  const origin = plane.origin.map((value, i) => value + u[i]! * center[0] + v[i]! * center[1]) as Vec3
  let thickness = 0
  const { positions } = body.mesh
  for (let i = 0; i < positions.length; i += 3)
    thickness = Math.max(
      thickness,
      -dot([positions[i]! - origin[0], positions[i + 1]! - origin[1], positions[i + 2]! - origin[2]], normal),
    )
  if (headed && headDepth >= thickness)
    throw new DirectInputError('DIRECT_HOLE_HEAD', 'The head passes through the body.', headField(o))
  const { brep } = callGeometryRust<{ brep: NurbsBrep }>('cad_hole_body', {
    body: { brep: body.brep },
    axis: normal.map(x => -x),
    origin,
    width: o.holeDiameter,
    depth: o.holeThrough ? thickness + THROUGH_MARGIN_MM : o.holeDepth,
    height: headDepth,
    secondary: headed ? o.holeHeadDiameter : 0,
    mode: headed ? o.holeKind : 'plain',
    point: o.holeThrough || o.holePointAngle === 180 ? 0 : coneHeight(o.holeDiameter / 2, o.holePointAngle),
  })
  return { ...body, brep, mesh: tessellateNurbsBrep(brep, DISPLAY_SEGMENTS) }
}
