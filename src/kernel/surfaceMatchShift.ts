import type { NurbsSurface } from './nurbsSurface'
import type { SurfaceJetBoundary } from './nurbsConstructors'

export interface SeamSpanShift {
  /** Seam parameters where the span begins and ends. */
  from: number
  to: number
  /** No point of the edited surface over this span moved farther. */
  upperMm: number
}
export interface SurfaceMatchShift {
  spans: SeamSpanShift[]
  oppositeEdgeKept: boolean
}

const gap = (a: number[], b: number[]) => Math.hypot(...a.map((x, i) => x - b[i]!))

/**
 * How far matching moved the edited surface, one bound per knot span of its seam.
 *
 * With active controls P, w before and Q, w' after, a point moves by
 * sum N w/W ((P - Q) + (w'/w - 1)(q - Q)): never farther than the largest control
 * shift plus the weight change times the size of the control hull that holds q.
 */
export function surfaceMatchShift(
  before: NurbsSurface,
  after: NurbsSurface,
  boundary: SurfaceJetBoundary,
): SurfaceMatchShift {
  const crossU = boundary[0] === 'u'
  const degree = crossU ? before.degreeV : before.degreeU
  const knots = crossU ? before.knotsV : before.knotsU
  const along = crossU ? before.controlPoints[0]!.length : before.controlPoints.length
  const across = crossU ? before.controlPoints.length : before.controlPoints[0]!.length
  const at = <T>(net: T[][], i: number, layer: number) => (crossU ? net[layer]![i]! : net[i]![layer]!)
  const layers = Array.from({ length: across }, (_, k) => k)
  const spans: SeamSpanShift[] = []
  for (let k = degree; k < along; k++) {
    if (!(knots[k + 1]! > knots[k]!)) continue
    const active = Array.from({ length: degree + 1 }, (_, j) => k - degree + j).flatMap(i =>
      layers.map(layer => ({
        p: at(before.controlPoints, i, layer),
        q: at(after.controlPoints, i, layer),
        ratio: at(after.weights, i, layer) / at(before.weights, i, layer) - 1,
      })),
    )
    const lo = [0, 1, 2].map(axis => Math.min(...active.map(c => c.q[axis]!)))
    const hi = [0, 1, 2].map(axis => Math.max(...active.map(c => c.q[axis]!)))
    const hull = gap(lo, hi)
    const upper = Math.max(...active.map(c => gap(c.p, c.q) + Math.abs(c.ratio) * hull))
    spans.push({ from: knots[k]!, to: knots[k + 1]!, upperMm: upper })
  }
  const far = boundary.endsWith('Max') ? 0 : across - 1
  const oppositeEdgeKept = Array.from({ length: along }, (_, i) => i).every(
    i =>
      gap(at(before.controlPoints, i, far), at(after.controlPoints, i, far)) === 0 &&
      at(before.weights, i, far) === at(after.weights, i, far),
  )
  return { spans, oppositeEdgeKept }
}
