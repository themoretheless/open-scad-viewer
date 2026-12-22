import type { NurbsCurve } from '../kernel/nurbsCurve'
import type { NurbsSurface } from '../kernel/nurbsSurface'

export type RunoutBoundary = 'uMin' | 'uMax' | 'vMin' | 'vMax'

const distance = (a: readonly number[], b: readonly number[]) => Math.hypot(a[0]! - b[0]!, a[1]! - b[1]!, a[2]! - b[2]!)

function distanceToSegment(p: readonly number[], a: readonly number[], b: readonly number[]) {
  const along = b.map((v, i) => v - a[i]!)
  const length2 = along.reduce((sum, v) => sum + v * v, 0)
  const t = length2 ? along.reduce((sum, v, i) => sum + v * (p[i]! - a[i]!), 0) / length2 : 0
  const clamped = Math.max(0, Math.min(1, t))
  return distance(
    p,
    a.map((v, i) => v + along[i]! * clamped),
  )
}

/**
 * Starting seam position (percent of the source domain) and tangent length for a G2 runout.
 * The transition has to climb from the source edge to the target curve, so both follow that
 * distance. They are only a proposal from the control nets; the kernel proves the result.
 */
export function runoutDefaults(source: NurbsSurface, boundary: RunoutBoundary, target: NurbsCurve) {
  const net = source.controlPoints
  const alongV = boundary === 'vMin' || boundary === 'vMax'
  const rows = alongV ? net : net[0]!.map((_, j) => net.map(row => row[j]!))
  const atEnd = boundary === 'uMax' || boundary === 'vMax'
  const edge = rows.map(row => row.at(atEnd ? -1 : 0)!)
  const width = rows.reduce((sum, row) => sum + distance(row[0]!, row.at(-1)!), 0) / rows.length
  const points = target.controlPoints
  const middle = [0, 1, 2].map(k => points.reduce((sum, p) => sum + p[k]!, 0) / points.length)
  const rise = Math.min(...edge.slice(1).map((point, i) => distanceToSegment(middle, edge[i]!, point)))
  if (!(rise > 0) || !(width > 0) || !Number.isFinite(rise / width)) return null
  // Keep the seam inside the source even when the curve is farther than the source is wide.
  const back = Math.max(0.05, Math.min(0.9, rise / width))
  return {
    position: Math.round((atEnd ? 1 - back : back) * 100),
    tangentLengthMm: Number(Math.min(rise, back * width).toPrecision(3)),
  }
}
