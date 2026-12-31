import { callGeometryRust } from '../kernel'
import { tessellateNurbsBrep, type NurbsBrep } from './core'

type Point = [number, number, number]
/** Numbers of the faces themselves; `null` where a face has no tangent plane, as at the tip of a cone. */
export interface SurfaceValues {
  /** Smallest and largest curvature, 1/mm: positive where the material bulges, negative where it is hollow. */
  low: (number | null)[]
  high: (number | null)[]
  /** 90° where the face looks along the direction, 0° beside it, −90° where it looks back. */
  slopesDeg: (number | null)[]
}
export interface SurfaceMap extends SurfaceValues {
  /** A triangle mesh of its own: a corner belongs to one face. */
  positions: number[]
  indices: number[]
  faces: number[]
}
export interface SurfaceProbe {
  face: number
  point: Point
  low: number | null
  high: number | null
  slopeDeg: number | null
}
const measure = (model: NurbsBrep, faces: number[], points: Point[], direction: Point) =>
  callGeometryRust<SurfaceValues & { points: Point[]; offMm: number[] }>('cad_surface_values', {
    model,
    faces,
    points,
    direction,
  })

/** Curvature and slope over the display mesh. Its detail changes where the numbers are shown, not the numbers. */
export function surfaceMap(model: NurbsBrep, direction: Point, segments: number): SurfaceMap {
  const mesh = tessellateNurbsBrep(model, segments)
  const known = new Map<string, number>()
  const owners: number[] = []
  const points: Point[] = []
  const indices = Array.from(mesh.indices, (vertex, corner) => {
    const face = mesh.faceIds[Math.floor(corner / 3)]!
    const key = `${face}:${vertex}`
    const found = known.get(key)
    if (found !== undefined) return found
    known.set(key, points.length)
    owners.push(face)
    points.push([mesh.positions[vertex * 3]!, mesh.positions[vertex * 3 + 1]!, mesh.positions[vertex * 3 + 2]!])
    return points.length - 1
  })
  const { low, high, slopesDeg } = measure(model, owners, points, direction)
  return { positions: points.flat(), indices, faces: Array.from(mesh.faceIds), low, high, slopesDeg }
}
/** The exact numbers of a face beside a picked point. */
export function probeSurface(model: NurbsBrep, face: number, near: Point, direction: Point): SurfaceProbe {
  const at = measure(model, [face], [near], direction)
  return { face, point: at.points[0]!, low: at.low[0]!, high: at.high[0]!, slopeDeg: at.slopesDeg[0]! }
}
