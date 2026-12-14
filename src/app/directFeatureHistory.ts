import type { BoreOperand, BorePlan, RidgeStock, RidgeFillet } from '../kernel/geometry/brep'

/** The B-rep remains the editable document geometry. Revision data can be
 * used to replace it only after replay against that exact geometry. */
interface History<S, P> {
  format: 'brep-feature/1'
  stock: S
  revisions: P[]
  cursor: number
  /** Maps every local revision into world coordinates. */
  placement?: number[][]
}
export type RidgeHistory = History<RidgeStock, RidgeFillet> & { kind: 'ridge' }
export type BoreHistory = History<BoreOperand, BorePlan> & { kind: 'bore' }
export type DirectFeatureHistory = RidgeHistory | BoreHistory

const record = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && !Array.isArray(v)
const number = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v)
const positive = (v: unknown) => number(v) && v > 0
const vector = (v: unknown, n: number) => Array.isArray(v) && v.length === n && v.every(number)
const keys = (v: Record<string, unknown>, list: string[]) => Object.keys(v).every(k => list.includes(k))
const pair = (v: unknown) => Array.isArray(v) && vector(v, 2) && v[0] > 0 && v[1] > v[0]
const optional = (v: unknown, check: (p: unknown) => boolean) => v === undefined || check(v)
const flag = (v: unknown) => typeof v === 'boolean'

function validEnd(e: unknown) {
  if (!record(e)) return false
  switch (e.kind) {
    case 'sharp':
      return keys(e, ['kind'])
    case 'round':
      return keys(e, ['kind', 'radiusMm']) && positive(e.radiusMm)
    case 'chamfer':
      return keys(e, ['kind', 'widthMm', 'depthMm']) && positive(e.widthMm) && positive(e.depthMm)
    case 'counterbore':
      return keys(e, ['kind', 'radiusMm', 'depthMm']) && positive(e.radiusMm) && positive(e.depthMm)
    default:
      return false
  }
}
function validBore(v: unknown) {
  if (
    !record(v) ||
    !keys(v, ['boreRadiusMm', 'ends', 'channel', 'cutHeightMm']) ||
    !positive(v.boreRadiusMm) ||
    !optional(v.cutHeightMm, positive) ||
    !Array.isArray(v.ends) ||
    v.ends.length !== 2 ||
    !v.ends.every(validEnd)
  )
    return false
  const c = v.channel
  return c === undefined || (record(c) && keys(c, ['radiiMm', 'zMm']) && pair(c.radiiMm) && pair(c.zMm))
}

export function isGearStock(x: unknown): x is Extract<BoreOperand, { kind: 'gear' }> {
  return record(x) && x.kind === 'gear' && boreStock(x) && Number(x.teeth) >= 3 && Number(x.teeth) <= 256
}
export function boreStock(s: Record<string, unknown>) {
  if (s.kind === 'gear')
    return (
      keys(s, [
        'kind',
        'module',
        'teeth',
        'height',
        'pressureAngle',
        'helixAngle',
        'herringbone',
        'bore',
        'internal',
        'rimWidth',
        'clearance',
        'backlash',
      ]) &&
      positive(s.module) &&
      positive(s.height) &&
      positive(s.teeth) &&
      Number.isSafeInteger(s.teeth) &&
      ['pressureAngle', 'helixAngle', 'rimWidth', 'clearance', 'backlash', 'bore'].every(k => optional(s[k], number)) &&
      optional(s.internal, flag) &&
      optional(s.herringbone, flag)
    )
  if (s.kind === 'tube')
    return (
      keys(s, ['kind', 'origin', 'axis', 'innerRadius', 'outerRadius', 'height']) &&
      positive(s.innerRadius) &&
      positive(s.outerRadius) &&
      positive(s.height) &&
      vector(s.origin, 3) &&
      vector(s.axis, 3)
    )
  // Only bound the stored source at the JSON boundary. Native validation
  // and complete wall checks precede every preview or replay.
  return (
    s.kind === undefined &&
    Array.isArray(s.bodies) &&
    s.bodies.length === 1 &&
    ['faces', 'loops', 'edges', 'vertices', 'shells'].every(
      k => Array.isArray(s[k]) && s[k].length > 0 && s[k].length <= 1048576,
    )
  )
}

/** A lower bound on the length scale of an arbitrary affine frame.
 * Use 1 / sqrt(||inverse||_1 ||inverse||_inf) for chord budgets. */
export function placementScale(m?: number[][]): number {
  if (m === undefined) return 1
  if (
    !Array.isArray(m) ||
    m.length !== 4 ||
    !m.every(r => vector(r, 4)) ||
    !m[3]!.every((v, i) => v === (i === 3 ? 1 : 0))
  )
    return 0
  const n = [0, 1, 2]
  const cofactor = n.map(i =>
    n.map(
      j =>
        m[(i + 1) % 3]![(j + 1) % 3]! * m[(i + 2) % 3]![(j + 2) % 3]! -
        m[(i + 1) % 3]![(j + 2) % 3]! * m[(i + 2) % 3]![(j + 1) % 3]!,
    ),
  )
  const determinant = n.reduce((v, i) => v + m[0]![i]! * cofactor[0]![i]!, 0)
  const norm = (transpose: boolean) =>
    Math.max(...n.map(i => n.reduce((v, j) => v + Math.abs(transpose ? cofactor[j]![i]! : cofactor[i]![j]!), 0)))
  const scale = Math.abs(determinant) / (Math.sqrt(norm(false)) * Math.sqrt(norm(true)))
  return Number.isFinite(scale) ? scale : 0
}

export function isFeatureHistory(value: unknown): value is DirectFeatureHistory {
  if (
    !record(value) ||
    !keys(value, ['format', 'kind', 'stock', 'revisions', 'cursor', 'placement']) ||
    !(placementScale(value.placement as number[][] | undefined) > 0) ||
    value.format !== 'brep-feature/1' ||
    !Array.isArray(value.revisions) ||
    !value.revisions.length ||
    value.revisions.length > 32 ||
    !number(value.cursor) ||
    !Number.isInteger(value.cursor) ||
    value.cursor < 0 ||
    value.cursor >= value.revisions.length ||
    !record(value.stock)
  )
    return false
  const s = value.stock
  if (value.kind === 'bore') return boreStock(s) && value.revisions.every(validBore)
  if (
    value.kind !== 'ridge' ||
    !keys(s, ['apex', 'rim', 'baseZMm', 'toleranceMm']) ||
    !vector(s.apex, 3) ||
    !number(s.baseZMm) ||
    !positive(s.toleranceMm) ||
    !Array.isArray(s.rim) ||
    s.rim.length < 3 ||
    s.rim.length > 16 ||
    !s.rim.every(p => vector(p, 3))
  )
    return false
  const n = s.rim.length
  return value.revisions.every(
    p =>
      record(p) &&
      keys(p, ['radiiMm', 'transitionMm', 'crownRadiusMm', 'trimToWalls']) &&
      Array.isArray(p.radiiMm) &&
      p.radiiMm.length === n &&
      p.radiiMm.every(positive) &&
      pair(p.transitionMm) &&
      optional(p.crownRadiusMm, positive) &&
      optional(p.trimToWalls, flag),
  )
}

/** Compare by content even when a JSON writer reordered object fields. */
export function sameFeatureData(a: unknown, b: unknown, depth = 0): boolean {
  if (a === b) return true
  if (depth > 64 || !a || !b || typeof a !== 'object' || typeof b !== 'object') return false
  if (Array.isArray(a) || Array.isArray(b))
    return (
      Array.isArray(a) &&
      Array.isArray(b) &&
      a.length === b.length &&
      a.every((v, i) => sameFeatureData(v, b[i], depth + 1))
    )
  if (!record(a) || !record(b)) return false
  const k = Object.keys(a)
  return (
    k.length === Object.keys(b).length && k.every(i => Object.hasOwn(b, i) && sameFeatureData(a[i], b[i], depth + 1))
  )
}

export function reviseFeature(history: DirectFeatureHistory, plan: RidgeFillet | BorePlan): DirectFeatureHistory {
  const current = history.revisions[history.cursor]
  if (sameFeatureData(current, plan)) return history
  const next = {
    ...history,
    revisions: [...history.revisions.slice(0, history.cursor + 1), plan],
    cursor: history.cursor + 1,
  }
  if (!isFeatureHistory(next)) throw Error('Invalid feature revision or the 32 revision limit was reached.')
  return next
}
