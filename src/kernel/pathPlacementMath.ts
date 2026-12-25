export type Vec3 = [number, number, number]

export const sub = (a: Vec3, b: Vec3): Vec3 => [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
export const len = (a: Vec3): number => Math.hypot(a[0], a[1], a[2])
export const dot = (a: Vec3, b: Vec3): number => a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
export const cross = (a: Vec3, b: Vec3): Vec3 => [
  a[1] * b[2] - a[2] * b[1],
  a[2] * b[0] - a[0] * b[2],
  a[0] * b[1] - a[1] * b[0],
]
export const unit = (a: Vec3): Vec3 => {
  const l = len(a)
  return [a[0] / l, a[1] / l, a[2] / l]
}
export const translation = (t: Vec3): number[][] => [
  [1, 0, 0, t[0]],
  [0, 1, 0, t[1]],
  [0, 0, 1, t[2]],
  [0, 0, 0, 1],
]

/** Rodrigues rotation matrix around unit `axis` about `pivot`, then shifted by `offset`. */
export function rotationAboutPoint(axis: Vec3, angle: number, pivot: Vec3, offset: Vec3 = [0, 0, 0]): number[][] {
  const c = Math.cos(angle),
    s = Math.sin(angle),
    k = 1 - c,
    [x, y, z] = axis
  const r: Vec3[] = [
    [c + x * x * k, x * y * k - z * s, x * z * k + y * s],
    [y * x * k + z * s, c + y * y * k, y * z * k - x * s],
    [z * x * k - y * s, z * y * k + x * s, c + z * z * k],
  ]
  const target: Vec3 = [pivot[0] + offset[0], pivot[1] + offset[1], pivot[2] + offset[2]]
  return [...r.map((row, i) => [...row, target[i]! - dot(row, pivot)]), [0, 0, 0, 1]]
}

/** Rotation taking unit `from` onto unit `to` about `pivot`, then translated by `offset`. */
export function alignedPlacement(from: Vec3, to: Vec3, pivot: Vec3, offset: Vec3): number[][] {
  const c = dot(from, to)
  const raw = cross(from, to)
  const s = len(raw)
  if (s < 1e-12) {
    if (c > 0) return translation(offset)
    // Opposite tangents: half turn about any axis perpendicular to `from`.
    const axis = unit(cross(from, Math.abs(from[0]) < 0.9 ? [1, 0, 0] : [0, 1, 0]))
    return rotationAboutPoint(axis, Math.PI, pivot, offset)
  }
  return rotationAboutPoint(unit(raw), Math.atan2(s, c), pivot, offset)
}

function closePoints(points: readonly Vec3[], closed: boolean): readonly Vec3[] {
  if (closed && points.length >= 2 && len(sub(points[points.length - 1]!, points[0]!)) > 1e-9) {
    return [...points, points[0]!]
  }
  return points
}

/** Total arc length of an open or closed polyline in millimetres. */
export function polylineArcLength(points: readonly Vec3[], closed = false): number {
  const pts = closePoints(points, closed)
  let total = 0
  for (let i = 1; i < pts.length; i++) total += len(sub(pts[i]!, pts[i - 1]!))
  return total
}

/**
 * Sample 1-based copy placements spaced evenly by arc length along a polyline.
 * Uses binary search over cumulative arc lengths (`O(log P)` per copy) and skips
 * zero-length segments so tangents remain well-defined.
 */
export function samplePolylinePlacements(
  points: readonly Vec3[],
  count: number,
  options: {
    closed?: boolean | undefined
    align?: boolean | undefined
    omitted?: ReadonlySet<number> | undefined
  } = {},
): { index: number; matrix: number[][] }[] {
  const closed = options.closed === true
  const align = options.align === true
  const omitted = options.omitted
  const pts = closePoints(points, closed)
  const cumulative = new Float64Array(pts.length)
  for (let i = 1; i < pts.length; i++) {
    cumulative[i] = cumulative[i - 1]! + len(sub(pts[i]!, pts[i - 1]!))
  }
  const total = cumulative[pts.length - 1]!
  if (!(total > 1e-9)) return []
  const denom = closed ? count : count - 1
  const segmentAt = (distance: number): number => {
    let lo = 1
    let hi = pts.length - 1
    while (lo < hi) {
      const mid = (lo + hi) >> 1
      if (cumulative[mid]! < distance) lo = mid + 1
      else hi = mid
    }
    while (lo > 1 && cumulative[lo] === cumulative[lo - 1]) lo--
    return lo
  }
  const tangentAt = (i: number): Vec3 => {
    for (let j = i; j < pts.length; j++) {
      const d = sub(pts[j]!, pts[j - 1]!)
      if (len(d) > 1e-12) return unit(d)
    }
    return unit(sub(pts[pts.length - 1]!, pts[0]!))
  }
  const start = pts[0]!
  const startTangent = align ? tangentAt(1) : start
  const out: { index: number; matrix: number[][] }[] = []
  for (let n = 1; n < count; n++) {
    if (omitted?.has(n)) continue
    const distance = (total * n) / denom
    const i = segmentAt(distance)
    const a = pts[i - 1]!
    const b = pts[i]!
    const span = cumulative[i]! - cumulative[i - 1]!
    const t = span > 0 ? (distance - cumulative[i - 1]!) / span : 1
    const at: Vec3 = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
    const offset = sub(at, start)
    out.push({
      index: n,
      matrix: align ? alignedPlacement(startTangent, tangentAt(i), start, offset) : translation(offset),
    })
  }
  return out
}
