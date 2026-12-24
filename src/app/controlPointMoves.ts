type Point = readonly number[]
export type ControlAxis = 'u' | 'v'

/** The control points along one direction of a net that pass through a point, and its place among them. */
function row(net: readonly (readonly Point[])[], u: number, v: number, axis: ControlAxis) {
  return axis === 'u' ? { points: net.map(line => line[v]!), at: u } : { points: net[u] ?? [], at: v }
}
const spatial = (p: Point): [number, number, number] => [p[0] ?? 0, p[1] ?? 0, p[2] ?? 0]
const between = (a: number[], b: number[], t: number) =>
  a.map((x, k) => x + (b[k]! - x) * t) as [number, number, number]

/** Moves a point along its net: 1 reaches the next control point, -1 the previous one. */
export function slideControlPoint(
  net: readonly (readonly Point[])[],
  u: number,
  v: number,
  axis: ControlAxis,
  amount: number,
): [number, number, number] | null {
  const { points, at } = row(net, u, v, axis)
  const [own, next] = [points[at], points[at + Math.sign(amount)]]
  if (!own || !next || !Number.isFinite(amount) || !amount) return null
  return between(spatial(own), spatial(next), Math.min(1, Math.abs(amount)))
}

/** Puts a point on the line of its two neighbours; the last one on the line of the two before it. */
export function alignControlPoint(
  net: readonly (readonly Point[])[],
  u: number,
  v: number,
  axis: ControlAxis,
): [number, number, number] | null {
  const { points, at } = row(net, u, v, axis)
  if (points.length < 3 || !points[at]) return null
  const [a, b] = at === 0 ? [1, 2] : at === points.length - 1 ? [at - 1, at - 2] : [at - 1, at + 1]
  const [own, from, to] = [spatial(points[at]!), spatial(points[a]!), spatial(points[b]!)]
  const way = to.map((x, k) => x - from[k]!)
  const size = way.reduce((sum, x) => sum + x * x, 0)
  if (size < 1e-18) return null
  return between(from, to, way.reduce((sum, x, k) => sum + x * (own[k]! - from[k]!), 0) / size)
}
