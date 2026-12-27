/** What a pointer catches while modeling. The kernel keeps the targets and finds the one that is caught. */
import { callGeometryRust } from '../kernel/geometry/kernel'
import type { NurbsCurve } from '../kernel/nurbsCurve'
import type { SceneView } from '../render/rendererContracts'
import type { DirectSketch, Point2 } from './directModeling'
import type { SketchPlane, Vec3 } from './directSketchGeometry'

export type SnapKind =
  | 'vertex'
  | 'midpoint'
  | 'center'
  | 'edge'
  | 'intersection'
  | 'axis'
  | 'grid'
  | 'quadrant'
  | 'tangent'
  | 'perpendicular'
  | 'origin'
  | 'bounds-center'
export interface SnapPoint {
  point: Vec3
  kind: SnapKind
}
/** What can be caught on one shape, in its own coordinates. */
export interface SnapGeometry {
  points: SnapPoint[]
  lines: [Vec3, Vec3][]
  /** Curves cut into short parts at growing parameters. */
  curves: { curve: NurbsCurve; breaks: number[] }[]
  /** Arcs in the plane of a sketch, angles in degrees. */
  arcs: { center: Vec3; radius: number; start: number; sweep: number }[]
}
export interface SnapShape {
  geometry: SnapGeometry
  plane?: SketchPlane | undefined
}
export interface SnapResult {
  point: Vec3
  kind: SnapKind | null
  guide: [Vec3, Vec3] | null
}
/** Three rows of four: a point goes to CSS pixels times the last row. */
export type SnapView = readonly number[]
export interface SnapOptions {
  view: SnapView
  /** How far from the pointer a target may be seen, in CSS pixels. */
  radius?: number
  /** Step of the grid, or zero, and the coordinates it holds. */
  grid: number
  gridAxes?: number[]
  geometry: boolean
  keypoints?: boolean
  relations?: boolean
  guides?: boolean
  /** Start of the move. */
  anchor?: Vec3 | undefined
  /** The move keeps to a coordinate axis or to a unit direction through its start. */
  along?: number | Vec3 | undefined
  /** The move keeps its height. */
  level?: boolean
  /** Targets that belong to no shape. */
  points?: SnapPoint[]
}

/** The view of a parallel projection. */
export function snapView(project: (p: Vec3) => readonly number[]): SnapView {
  const origin = project([0, 0, 0])
  const axes = [project([1, 0, 0]), project([0, 1, 0]), project([0, 0, 1])]
  return [0, 1].flatMap(row => [...axes.map(axis => axis[row]! - origin[row]!), origin[row]!]).concat(0, 0, 0, 1)
}

const kept = new WeakMap<SnapGeometry, string>()
const released = new FinalizationRegistry<string>(handle => {
  try {
    callGeometryRust('cad_snap_targets', { dispose: handle })
  } catch {
    /* A closed kernel has let its targets go. */
  }
})
/** The kernel keeps the targets of a shape for as long as the shape is in use here. */
export function keptSnapTargets(geometry: SnapGeometry): string {
  let handle = kept.get(geometry)
  if (handle === undefined) {
    handle = callGeometryRust<string>('cad_snap_targets', geometry)
    kept.set(geometry, handle)
    released.register(geometry, handle)
  }
  return handle
}

/** The target of a move: distances are measured on the screen, in CSS pixels. */
export function resolveModelingSnap(point: Vec3, shapes: readonly SnapShape[], options: SnapOptions): SnapResult {
  const { along, radius = 10, gridAxes = [0, 1, 2], keypoints = true, relations = true, guides = false } = options
  return callGeometryRust('cad_snap', {
    ...options,
    point,
    radius,
    gridAxes,
    keypoints,
    relations,
    guides,
    ...(typeof along === 'number' ? { axis: along } : { line: along }),
    shapes: options.geometry
      ? shapes.map(({ geometry, plane }) => ({ targets: keptSnapTargets(geometry), plane }))
      : [],
  })
}

export interface SketchPointer {
  /** Coordinates on the sketch plane; nothing when the plane is seen edge-on or lies behind. */
  point: Point2 | null
  /** The point is one of the targets. */
  caught: boolean
  /** Lines of the screen the pointer was levelled with. */
  guides: { vertical: boolean; position: number }[]
}
/** The place of a sketch plane under the pointer of the scene, levelled with points and caught by targets. */
export function sketchPointer(
  view: SceneView,
  cursor: Point2,
  plane: SketchPlane,
  { targets, level = [] }: { targets?: SnapGeometry | undefined; level?: Vec3[] },
): SketchPointer {
  return callGeometryRust('cad_sketch_pointer', {
    ...view,
    cursor,
    plane,
    radius: 10,
    level,
    levelRadius: 8,
    shapes: targets ? [{ targets: keptSnapTargets(targets) }] : [],
  })
}

export function sketchSnapGeometry(sketch: DirectSketch): SnapGeometry {
  return callGeometryRust('cad_sketch_keypoints', { sketch })
}
