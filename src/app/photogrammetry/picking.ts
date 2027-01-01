import type { PhotoPoint } from './size'

export interface PhotoRay {
  origin: readonly number[]
  /** Of length one. */
  direction: readonly number[]
}
type Numbers = ArrayLike<number>

/** Nearest triangle hit from either side: its number and the weights of its three corners. */
export function rayTriangle(
  ray: PhotoRay,
  positions: Numbers,
  triangles: Numbers,
): { triangle: number; weights: PhotoPoint } | null {
  const [ox, oy, oz] = ray.origin as [number, number, number]
  const [dx, dy, dz] = ray.direction as [number, number, number]
  let nearest = Infinity
  let hit: { triangle: number; weights: PhotoPoint } | null = null
  for (let t = 0; t + 2 < triangles.length; t += 3) {
    const a = triangles[t]! * 3
    const b = triangles[t + 1]! * 3
    const c = triangles[t + 2]! * 3
    const ax = positions[a]!
    const ay = positions[a + 1]!
    const az = positions[a + 2]!
    const ux = positions[b]! - ax
    const uy = positions[b + 1]! - ay
    const uz = positions[b + 2]! - az
    const vx = positions[c]! - ax
    const vy = positions[c + 1]! - ay
    const vz = positions[c + 2]! - az
    const px = dy * vz - dz * vy
    const py = dz * vx - dx * vz
    const pz = dx * vy - dy * vx
    const det = ux * px + uy * py + uz * pz
    if (det === 0) continue
    const sx = ox - ax
    const sy = oy - ay
    const sz = oz - az
    const u = (sx * px + sy * py + sz * pz) / det
    if (!(u >= 0 && u <= 1)) continue
    const qx = sy * uz - sz * uy
    const qy = sz * ux - sx * uz
    const qz = sx * uy - sy * ux
    const v = (dx * qx + dy * qy + dz * qz) / det
    if (!(v >= 0 && u + v <= 1)) continue
    const distance = (vx * qx + vy * qy + vz * qz) / det
    if (distance <= 0 || distance >= nearest) continue
    nearest = distance
    hit = { triangle: t / 3, weights: [1 - u - v, u, v] }
  }
  return hit
}

/** Of every `step`-th point within `radius` of the ray: the best aimed one of the front layer. */
export function rayPoint(ray: PhotoRay, positions: Numbers, radius: number, step = 1): number | null {
  const near: { point: number; along: number; beside: number }[] = []
  for (let point = 0; point * 3 < positions.length; point += step) {
    const to = [0, 1, 2].map(axis => positions[point * 3 + axis]! - ray.origin[axis]!)
    const along = to.reduce((sum, value, axis) => sum + value * ray.direction[axis]!, 0)
    const beside = Math.hypot(...to.map((value, axis) => value - along * ray.direction[axis]!))
    if (along > 0 && beside <= radius) near.push({ point, along, beside })
  }
  const front = near.reduce((least, entry) => Math.min(least, entry.along), Infinity) + 2 * radius
  const layer = near.filter(entry => entry.along <= front).sort((a, b) => a.beside - b.beside)
  return layer[0]?.point ?? null
}
