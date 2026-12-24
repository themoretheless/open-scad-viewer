export interface StrengthField {
  positions: readonly number[]
  indices: readonly number[]
  use: readonly number[]
}

/** Blue at rest, yellow at half of the limit, red from the limit on. */
export function strengthColor(share: number, light = 1): string {
  const stops = [
    [58, 110, 200],
    [235, 205, 80],
    [214, 48, 49],
  ]
  const at = Math.min(1, Math.max(0, share)) * 2,
    i = Math.min(1, Math.floor(at))
  const mix = stops[i]!.map((a, k) => Math.round((a + (stops[i + 1]![k]! - a) * (at - i)) * light))
  return `rgb(${mix.join(',')})`
}

export interface PaintedTriangle {
  points: [number, number][]
  depth: number
  color: string
}

/** Triangles seen from `yaw` and `pitch` (radians) in a square of `size`, far ones first. */
export function projectStrengthField(
  field: StrengthField,
  yaw: number,
  pitch: number,
  size: number,
): PaintedTriangle[] {
  const count = field.positions.length / 3
  if (!count) return []
  const low = [Infinity, Infinity, Infinity],
    high = [-Infinity, -Infinity, -Infinity]
  field.positions.forEach((value, i) => {
    low[i % 3] = Math.min(low[i % 3]!, value)
    high[i % 3] = Math.max(high[i % 3]!, value)
  })
  const center = low.map((a, k) => (a + high[k]!) / 2),
    scale = (size * 0.92) / (Math.hypot(...low.map((a, k) => high[k]! - a)) || 1)
  const [cy, sy, cp, sp] = [Math.cos(yaw), Math.sin(yaw), Math.cos(pitch), Math.sin(pitch)]
  const view = Array.from({ length: count }, (_, i) => {
    const [x, y, z] = [0, 1, 2].map(k => field.positions[3 * i + k]! - center[k]!) as [number, number, number]
    const right = cy * x + sy * y,
      away = -sy * x + cy * y
    return [right, cp * z + sp * away, cp * away - sp * z] as const
  })
  const result: PaintedTriangle[] = []
  for (let t = 0; t < field.indices.length; t += 3) {
    const ids = [0, 1, 2].map(k => field.indices[t + k]!) as [number, number, number]
    const [a, b, c] = ids.map(i => view[i]!) as [(typeof view)[0], (typeof view)[0], (typeof view)[0]]
    const u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]] as const,
      v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]] as const
    const facing = u[0] * v[1] - u[1] * v[0]
    if (facing <= 0) continue
    const area = Math.hypot(facing, u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2])
    const share = Math.max(...ids.map(i => field.use[i]!))
    result.push({
      points: [a, b, c].map(p => [size / 2 + p[0] * scale, size / 2 - p[1] * scale]),
      depth: a[2] + b[2] + c[2],
      color: strengthColor(share, 0.65 + (0.35 * facing) / area),
    })
  }
  return result.sort((a, b) => b.depth - a.depth)
}
