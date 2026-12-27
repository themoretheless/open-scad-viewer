/**
 * Choosing thin things with the pointer: the place of a line or a point that
 * lies within a few pixels of it. Distances are measured on the screen, in
 * picking radii.
 */
import type { Vec3 } from '../../kernel/geometry/math3d'

export interface ScreenPlace {
  /** Distance from the pointer in picking radii, at most one. */
  readonly distance: number
  /** Position in the coordinates of the body. */
  readonly point: Vec3
  /** Distance from the eye along the view. */
  readonly depth: number
}

/** Rows of the view: across, up, distance from the near plane, along, distance from the section plane. */
const ROWS = 5
const [X, Y, NEAR, ALONG, SECTION] = [0, 1, 2, 3, 4]

const mix = (a: number, b: number, t: number) => a + (b - a) * t

export class PointerView {
  private readonly planes: Float64Array
  private from = new Float64Array(ROWS)
  private to = new Float64Array(ROWS)

  /** `rows` give the pointer the coordinates 0, 0 and the picking radius the length of one. */
  private constructor(private readonly rows: Float64Array) {
    // A ball can be seen near the pointer when it reaches into all six half spaces.
    const planes = [
      [ALONG, 1, X],
      [ALONG, -1, X],
      [ALONG, 1, Y],
      [ALONG, -1, Y],
      [NEAR, 0, X],
      [SECTION, 0, X],
    ] as const
    this.planes = new Float64Array(planes.length * 5)
    planes.forEach(([row, sign, side], index) => {
      const at = index * 5
      for (let k = 0; k < 4; k++) this.planes[at + k] = rows[row * 4 + k]! + sign * rows[side * 4 + k]!
      this.planes[at + 4] = Math.hypot(this.planes[at]!, this.planes[at + 1]!, this.planes[at + 2]!)
    })
  }

  /**
   * `rect` and `client` are in CSS pixels, `section` is the plane whose
   * positive side stays visible.
   */
  static at(
    viewProjection: ArrayLike<number>,
    rect: readonly [left: number, top: number, width: number, height: number],
    client: readonly [number, number],
    radius: number,
    section: { readonly normal: Vec3; readonly offset: number } | null,
  ): PointerView | null {
    const [left, top, width, height] = rect
    if (!(width > 0 && height > 0)) return null
    const x = ((client[0] - left) / width) * 2 - 1
    const y = 1 - ((client[1] - top) / height) * 2
    const rows = new Float64Array(ROWS * 4)
    for (let k = 0; k < 4; k++) {
      const along = viewProjection[12 + k]!
      rows[X! * 4 + k] = ((viewProjection[k]! - x * along) * width) / (2 * radius)
      rows[Y! * 4 + k] = ((viewProjection[4 + k]! - y * along) * height) / (2 * radius)
      rows[NEAR! * 4 + k] = viewProjection[8 + k]!
      rows[ALONG! * 4 + k] = along
      rows[SECTION! * 4 + k] = section ? (section.normal[k] ?? -section.offset) : Number(k === 3)
    }
    return rows.every(Number.isFinite) ? new PointerView(rows) : null
  }

  /** The same view in the coordinates of a body with this placement. */
  of(transform: ArrayLike<number>): PointerView {
    const rows = new Float64Array(ROWS * 4)
    for (let row = 0; row < ROWS; row++)
      for (let k = 0; k < 4; k++)
        for (let i = 0; i < 4; i++) rows[row * 4 + k]! += this.rows[row * 4 + i]! * transform[i * 4 + k]!
    return new PointerView(rows)
  }

  /** False when nothing inside the ball can be near the pointer. */
  reaches(x: number, y: number, z: number, radius: number): boolean {
    const p = this.planes
    for (let at = 0; at < p.length; at += 5)
      if (p[at]! * x + p[at + 1]! * y + p[at + 2]! * z + p[at + 3]! + radius * p[at + 4]! < 0) return false
    return true
  }

  /** Nearest place of the line through the points `first` to `last - 1`, when it passes near the pointer. */
  line(points: ArrayLike<number>, first: number, last: number): ScreenPlace | null {
    let best = Infinity
    let at = first
    let along = 0
    this.project(points, first, this.from)
    for (let next = first + 1; next < last; next++) {
      this.project(points, next, this.to)
      const t = nearestParameter(this.from, this.to)
      const distance = this.distance(this.from, this.to, t)
      if (distance < best) [best, at, along] = [distance, next - 1, t]
      ;[this.from, this.to] = [this.to, this.from]
    }
    return best <= 1 ? this.place(points, at, at + 1, along, best) : null
  }

  point(points: ArrayLike<number>, index: number): ScreenPlace | null {
    const { from } = this
    this.project(points, index, from)
    if (from[NEAR!]! < 0 || from[SECTION!]! < 0) return null
    const distance = this.distance(from, from, 0)
    return distance <= 1 ? this.place(points, index, index, 0, distance) : null
  }

  private project(points: ArrayLike<number>, index: number, out: Float64Array) {
    const [x, y, z] = [points[index * 3]!, points[index * 3 + 1]!, points[index * 3 + 2]!]
    const { rows } = this
    for (let row = 0; row < ROWS; row++)
      out[row] = rows[row * 4]! * x + rows[row * 4 + 1]! * y + rows[row * 4 + 2]! * z + rows[row * 4 + 3]!
  }

  private distance(a: Float64Array, b: Float64Array, t: number): number {
    const along = mix(a[ALONG!]!, b[ALONG!]!, t)
    const distance = Math.hypot(mix(a[X!]!, b[X!]!, t), mix(a[Y!]!, b[Y!]!, t)) / along
    return along > 0 && Number.isFinite(distance) ? distance : Infinity
  }

  private place(points: ArrayLike<number>, a: number, b: number, t: number, distance: number): ScreenPlace {
    const point = [0, 1, 2].map(axis => mix(points[a * 3 + axis]!, points[b * 3 + axis]!, t)) as Vec3
    const { rows } = this
    const depth = [0, 1, 2].reduce((sum, axis) => sum + rows[ALONG! * 4 + axis]! * point[axis]!, rows[ALONG! * 4 + 3]!)
    return { distance, point, depth }
  }
}

/** Where the visible part of a segment comes nearest to the pointer; NaN when nothing of it is visible. */
function nearestParameter(a: Float64Array, b: Float64Array): number {
  let start = 0
  let end = 1
  for (const row of [NEAR!, SECTION!]) {
    const [u, v] = [a[row]!, b[row]!]
    if (u < 0 && v < 0) return NaN
    if (u < 0) start = Math.max(start, u / (u - v))
    else if (v < 0) end = Math.min(end, u / (u - v))
  }
  const [w0, w1] = [mix(a[ALONG!]!, b[ALONG!]!, start), mix(a[ALONG!]!, b[ALONG!]!, end)]
  if (start > end || !(w0 > 0 && w1 > 0)) return NaN
  const [x0, y0] = [mix(a[X!]!, b[X!]!, start) / w0, mix(a[Y!]!, b[Y!]!, start) / w0]
  const dx = mix(a[X!]!, b[X!]!, end) / w1 - x0
  const dy = mix(a[Y!]!, b[Y!]!, end) / w1 - y0
  const length = dx * dx + dy * dy
  const onScreen = length > 0 ? Math.max(0, Math.min(1, -(x0 * dx + y0 * dy) / length)) : 0
  // Equal steps on the screen are not equal steps in space.
  const inSpace = (onScreen * w0) / (w1 + onScreen * (w0 - w1))
  return mix(start, end, inSpace)
}
