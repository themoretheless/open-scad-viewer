import type { PhotoCamera, PhotoSurface } from './kernel'
import type { PhotoPoint } from './size'
import type { PhotoSolid } from './solid'

type Numbers = ArrayLike<number>
type Vector3 = [number, number, number]
interface Plane {
  normal: readonly number[]
  offset: number
}

/** Axes a user can point at: the first corner is the origin, and Z goes up from the table. */
export interface PhotoPlacement {
  /** Known only with a table: X follows the longest side of the body lying on it. */
  onTable: boolean
  size: Vector3
  place(point: PhotoPoint): Vector3
  /** From the placed axes to the reconstruction. */
  back(point: PhotoPoint): Vector3
}

const dot = (a: readonly number[], b: readonly number[]) => a[0]! * b[0]! + a[1]! * b[1]! + a[2]! * b[2]!
const cross = (a: Vector3, b: Vector3): Vector3 => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
]
const join = (a: Vector3, s: number, b: Vector3, t: number) => a.map((v, k) => v * s + b[k]! * t) as Vector3
const unit = (a: readonly number[]) => a.map(v => v / Math.hypot(...a)) as Vector3

/** Outline of points in a plane, counter-clockwise. */
function hull(points: [number, number][]): [number, number][] {
  points.sort((a, b) => a[0] - b[0] || a[1] - b[1])
  const half = (list: [number, number][]) => {
    const kept: [number, number][] = []
    for (const p of list) {
      while (kept.length > 1) {
        const [a, b] = kept.slice(-2) as [[number, number], [number, number]]
        if ((b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) > 0) break
        kept.pop()
      }
      kept.push(p)
    }
    return kept.slice(0, -1)
  }
  return [...half(points), ...half(points.reverse())]
}

/** Turn, at most 45 degrees either way, that lays the smallest rectangle along the axes. */
function rectangleTurn(points: [number, number][]): number {
  const outline = hull(points)
  let best = { area: Infinity, turn: 0 }
  outline.forEach((from, i) => {
    const to = outline[(i + 1) % outline.length]!
    const quarter = Math.PI / 2
    const edge = Math.atan2(to[1] - from[1], to[0] - from[0])
    const turn = edge - quarter * Math.round(edge / quarter)
    const [c, s] = [Math.cos(turn), Math.sin(turn)]
    const spread = (of: (p: [number, number]) => number) => {
      const values = outline.map(of)
      return Math.max(...values) - Math.min(...values)
    }
    const area = spread(p => p[0] * c + p[1] * s) * spread(p => p[1] * c - p[0] * s)
    if (area < best.area * (1 - 1e-9)) best = { area, turn }
  })
  return best.turn
}

function bounds(positions: Numbers, axes: Vector3[]): { low: Vector3; size: Vector3 } {
  const low: Vector3 = [Infinity, Infinity, Infinity]
  const high: Vector3 = [-Infinity, -Infinity, -Infinity]
  const count = positions.length / 3
  for (let i = 0; i < count; i++) {
    const p = [positions[i * 3]!, positions[i * 3 + 1]!, positions[i * 3 + 2]!]
    for (let k = 0; k < 3; k++) {
      const value = dot(axes[k]!, p)
      if (value < low[k]!) low[k] = value
      if (value > high[k]!) high[k] = value
    }
  }
  return count ? { low, size: low.map((v, k) => high[k]! - v) as Vector3 } : { low: [0, 0, 0], size: [0, 0, 0] }
}

/** Without a table the directions of the reconstruction stay. */
export function photoPlacement(positions: Numbers, base: Plane | null = null): PhotoPlacement {
  const up: Vector3 = base ? unit(base.normal) : [0, 0, 1]
  const near: Vector3 = Math.abs(up[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]
  let along = unit(join(near, 1, up, -dot(near, up)))
  if (base) {
    const beside = cross(up, along)
    const flat: [number, number][] = []
    for (let i = 0; i < positions.length; i += 3) {
      const p = [positions[i]!, positions[i + 1]!, positions[i + 2]!]
      flat.push([dot(along, p), dot(beside, p)])
    }
    const turn = flat.length ? rectangleTurn(flat) : 0
    along = join(along, Math.cos(turn), beside, Math.sin(turn))
    const [x, y] = bounds(positions, [along, cross(up, along), up]).size
    if (y > x * (1 + 1e-6)) along = cross(up, along)
  }
  const axes: [Vector3, Vector3, Vector3] = [along, cross(up, along), up]
  const { low, size } = bounds(positions, axes)
  return {
    onTable: base !== null,
    size,
    place: point => axes.map((axis, k) => dot(axis, point) - low[k]!) as Vector3,
    back: point =>
      [0, 1, 2].map(k => axes.reduce((sum, axis, i) => sum + axis[k]! * (point[i]! + low[i]!), 0)) as Vector3,
  }
}

function placed<T extends { positions: Numbers }>(mesh: T, placement: PhotoPlacement) {
  const positions = new Float64Array(mesh.positions.length)
  // What is left of a corner at the origin after rounding would be written as 1e-17.
  const none = 1e-12 * Math.max(...placement.size)
  for (let i = 0; i < positions.length; i += 3) {
    const point = placement.place([mesh.positions[i]!, mesh.positions[i + 1]!, mesh.positions[i + 2]!])
    for (let k = 0; k < 3; k++) positions[i + k] = Math.abs(point[k]!) < none ? 0 : point[k]!
  }
  return { ...mesh, positions }
}

/** The same surface, and its copy for the document, standing at the origin. */
export function placedSurface(surface: PhotoSurface, placement: PhotoPlacement): PhotoSurface {
  const { documentSurface, ...rest } = placed(surface, placement)
  return documentSurface ? { ...rest, documentSurface: placed(documentSurface, placement) } : rest
}

/** Triangles of a body that the photos showed. */
export function seenTriangles({ triangles, filled }: Pick<PhotoSolid, 'triangles' | 'filled'>): Uint32Array {
  const kept: number[] = []
  for (let i = 0; i < triangles.length; i += 3) {
    const [a, b, c] = [triangles[i]!, triangles[i + 1]!, triangles[i + 2]!]
    if (!filled[a] && !filled[b] && !filled[c]) kept.push(a, b, c)
  }
  return Uint32Array.from(kept)
}

/** Share of the skin that no photo showed, without the underside, which nobody can photograph. */
export function unseenShare(solid: Pick<PhotoSolid, 'positions' | 'triangles' | 'filled' | 'report'>): number {
  const { positions, triangles, filled, report } = solid
  if (!report.base) return report.filledShare
  const { normal, offset } = report.base
  const at = (i: number): Vector3 => [positions[i * 3]!, positions[i * 3 + 1]!, positions[i * 3 + 2]!]
  let all = 0
  let unseen = 0
  for (let i = 0; i < triangles.length; i += 3) {
    const corners = [triangles[i]!, triangles[i + 1]!, triangles[i + 2]!]
    const [a, b, c] = corners.map(at) as [Vector3, Vector3, Vector3]
    if ([a, b, c].every(p => dot(normal, p) - offset < report.spacing)) continue
    const area = Math.hypot(...cross(join(b, 1, a, -1), join(c, 1, a, -1))) / 2
    all += area
    if (corners.some(corner => filled[corner])) unseen += area
  }
  return all > 0 ? unseen / all : report.filledShare
}

/** Whether the cameras stand around the body without a gap of a quarter turn or more. */
export function camerasAround(cameras: readonly PhotoCamera[], placement: PhotoPlacement): boolean {
  if (!placement.onTable) return false
  const angles = cameras.map(({ rotation, translation }) => {
    const center = [0, 1, 2].map(k => -rotation.reduce((sum, row, i) => sum + row[k]! * translation[i]!, 0))
    const [x, y] = placement.place(center as unknown as PhotoPoint)
    return Math.atan2(y - placement.size[1] / 2, x - placement.size[0] / 2)
  })
  angles.sort((a, b) => a - b)
  const gaps = angles.map((angle, i) => (angles[i + 1] ?? angles[0]! + 2 * Math.PI) - angle)
  return gaps.length > 0 && Math.max(...gaps) < Math.PI / 2
}
