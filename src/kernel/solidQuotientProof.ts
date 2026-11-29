import type { NurbsBrep } from './geometry/brep'
import { callGeometryRust } from './geometry/kernel'

export interface QuotientProof {
  collapsedEnd: number
  poleEdge: number
  poleVertex: number
  proven: boolean
  cells: number
  reason: string
  sourceFrame: number[][] | null
  weightedBounds: [number, number, number, number] | null
  dominanceMarginLower: number | null
  bandMarginsLower: number[] | null
  sourceSurface: NurbsBrep['faces'][number]['surface']
}
export function quotientExpectation(model: NurbsBrep, face: number) {
  const f = model.faces[face]!,
    s = f.surface,
    p = s.controlPoints,
    u = [s.knotsU[s.degreeU], s.knotsU[p.length]],
    v = [s.knotsV[s.degreeV], s.knotsV[p[0]!.length]]
  const eq = (a: number[], b: number[]) => a.length === b.length && a.every((n, k) => n === b[k])
  for (const loop of [f.outer, ...f.holes])
    for (const ce of model.loops[loop]!.coedges) {
      const edge = model.edges[ce.edge]!,
        curve = ce.pcurve,
        pole = model.vertices[edge.vertices[0]!]!.point
      if (
        edge.vertices[0] !== edge.vertices[1] ||
        !edge.curve.controlPoints.every(p => eq(p, pole)) ||
        curve.degree !== 1 ||
        curve.controlPoints.length !== 2
      )
        continue
      const [a, b] = curve.controlPoints as [number[], number[]]
      if (a[0] !== b[0] || !((a[1] === v[0] && b[1] === v[1]) || (a[1] === v[1] && b[1] === v[0]))) continue
      const end = u.findIndex(x => x === a[0])
      if (end < 0) continue
      const index = (i: number) => (end === 0 ? i : p.length - 1 - i)
      if (!p[index(0)]!.every(point => eq(point, pole))) continue
      const clamped = (k: number[], d: number) =>
        k.length === 2 * (d + 1) &&
        k.slice(0, d + 1).every(v => v === k[d]) &&
        k.slice(d + 1).every(v => v === k[d + 1])
      const supported =
        !s.periodicU &&
        !s.periodicV &&
        s.degreeU >= 2 &&
        s.degreeU <= 8 &&
        s.degreeV <= 8 &&
        p.length === s.degreeU + 1 &&
        p[0]!.length === s.degreeV + 1 &&
        clamped(s.knotsU, s.degreeU) &&
        clamped(s.knotsV, s.degreeV)
      return {
        collapsedEnd: end,
        poleEdge: ce.edge,
        poleVertex: edge.vertices[0]!,
        sourceEvidence: surfaceEvidence(s),
        sourceFrame: supported
          ? [p[index(0)]![0]!, p[index(1)]![0]!, p[index(2)]![0]!, p[index(2)]![p[0]!.length - 1]!]
          : null,
      }
    }
  return null
}
export function surfaceEvidence(s: NurbsBrep['faces'][number]['surface']): number[] | null {
  if (
    !s ||
    !Number.isSafeInteger(s.degreeU) ||
    !Number.isSafeInteger(s.degreeV) ||
    !Array.isArray(s.knotsU) ||
    !Array.isArray(s.knotsV) ||
    !Array.isArray(s.controlPoints) ||
    s.controlPoints.length < 2 ||
    !Array.isArray(s.controlPoints[0]) ||
    s.controlPoints[0].length < 2 ||
    !Array.isArray(s.weights)
  )
    return null
  const p = s.controlPoints,
    rows = p.length,
    columns = p[0]!.length
  if (
    !p.every(
      row =>
        Array.isArray(row) && row.length === columns && row.every(point => Array.isArray(point) && point.length === 3),
    ) ||
    s.weights.length !== rows ||
    !s.weights.every(row => Array.isArray(row) && row.length === columns) ||
    (s.periodicU != null && typeof s.periodicU !== 'boolean') ||
    (s.periodicV != null && typeof s.periodicV !== 'boolean')
  )
    return null
  const values = [
    s.degreeU,
    s.degreeV,
    s.knotsU.length,
    ...s.knotsU,
    s.knotsV.length,
    ...s.knotsV,
    rows,
    columns,
    ...p.flat(2),
    ...s.weights.flat(),
    Number(s.periodicU ?? false),
    Number(s.periodicV ?? false),
  ]
  return values.every(Number.isFinite) ? values : null
}
export function validQuotient(
  expected: ReturnType<typeof quotientExpectation>,
  q: QuotientProof,
  remaining: number,
): boolean {
  if (
    !expected ||
    remaining < 256 ||
    q.collapsedEnd !== expected.collapsedEnd ||
    q.poleEdge !== expected.poleEdge ||
    q.poleVertex !== expected.poleVertex ||
    typeof q.proven !== 'boolean' ||
    !Number.isSafeInteger(q.cells) ||
    q.cells < 0 ||
    q.cells > 256 ||
    q.cells > remaining
  )
    return false
  const evidence = surfaceEvidence(q.sourceSurface)
  if (
    !evidence ||
    !expected.sourceEvidence ||
    evidence.length !== expected.sourceEvidence.length ||
    !evidence.every((n, k) => n === expected.sourceEvidence![k])
  )
    return false
  if (expected.sourceFrame === null) {
    if (q.sourceFrame !== null) return false
  } else if (
    !Array.isArray(q.sourceFrame) ||
    q.sourceFrame.length !== 4 ||
    !q.sourceFrame.every(
      (row, j) =>
        Array.isArray(row) &&
        row.length === 3 &&
        row.every((n, k) => Number.isFinite(n) && n === expected.sourceFrame![j]![k]),
    )
  )
    return false
  if (q.cells === 0)
    return (
      !q.proven &&
      ['unsupported-chart', 'boundary-not-collapsed', 'weighted-order-not-proven', 'frame-not-separated'].includes(
        q.reason,
      ) &&
      q.weightedBounds === null &&
      q.dominanceMarginLower === null &&
      q.bandMarginsLower === null
    )
  if (q.reason === 'weight-not-separated')
    return !q.proven && q.weightedBounds === null && q.dominanceMarginLower === null && q.bandMarginsLower === null
  if (
    q.cells !== 256 ||
    !Array.isArray(q.weightedBounds) ||
    q.weightedBounds.length !== 4 ||
    !q.weightedBounds.every(Number.isFinite) ||
    typeof q.dominanceMarginLower !== 'number' ||
    !Number.isFinite(q.dominanceMarginLower)
  )
    return false
  const [a, b, e, c] = q.weightedBounds,
    margin = q.dominanceMarginLower
  if (e < 0 || c < 0) return false
  if (
    q.bandMarginsLower !== null &&
    (!Array.isArray(q.bandMarginsLower) ||
      q.bandMarginsLower.length !== 16 ||
      !q.bandMarginsLower.every(Number.isFinite) ||
      Math.min(...q.bandMarginsLower) !== margin)
  )
    return false
  if (q.proven) {
    if (a <= 0 || b <= 0 || margin <= 0) return false
    if (q.reason === 'global-weighted-quotient-dominance')
      return (
        q.bandMarginsLower === null &&
        callGeometryRust<boolean>('cad_client_geometry', {
          operation: 'quotientWitness',
          bounds: q.weightedBounds,
          margin,
        })
      )
    return (
      q.reason === 'global-localized-weighted-quotient-dominance' &&
      q.bandMarginsLower !== null &&
      q.bandMarginsLower.every(m => m > 0)
    )
  }
  return q.reason === 'weighted-projection-not-proven' && (a <= 0 || b <= 0 || margin <= 0)
}
