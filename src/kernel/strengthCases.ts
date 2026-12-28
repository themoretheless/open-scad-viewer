import type { SolidStrengthResult } from './solidStrength'

type Vec3 = [number, number, number]
export interface StrengthSurface {
  positions: ArrayLike<number>
  indices: ArrayLike<number>
}
export interface WeakSpot {
  pointMm: Vec3
  /** Share of the material limit. */
  use: number
  /** The load case that gives this share. */
  loadCase: number
}
export interface StrengthEnvelope {
  field: SolidStrengthResult['field']
  /** The load case that decides at each vertex. */
  governing: number[]
  /** Vertices beside a fixed or loaded face, where the model itself concentrates the stress. */
  contact: boolean[]
  zoneMm: number
  /** Most used places away from the contact faces, worst first. */
  spots: WeakSpot[]
  /** Largest share beside the contact faces; zero when there is no such vertex. */
  contactUse: number
}

const SPOTS = 5

/** Infill densities to choose from; below 10% a print loses its shape, above 50% solid is simpler. */
export const INFILL_DENSITIES = [0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5] as const

/**
 * The lightest infill that keeps the reserve, each candidate solved in full by
 * `solve`; `best` is `null` when none does, and the result `undefined` when
 * `solve` was stopped. Dense cells break at a smaller strain than light ones,
 * so the reserve need not grow with the density and no candidate is skipped.
 */
export async function lightestInfill<T extends { reserve: number }>(
  target: number,
  solve: (density: number) => Promise<T | undefined>,
): Promise<{ best: T | null; tried: T[] } | undefined> {
  const tried: T[] = []
  for (const density of INFILL_DENSITIES) {
    const result = await solve(density)
    if (!result) return undefined
    tried.push(result)
    if (result.reserve >= target) return { best: result, tried }
  }
  return { best: null, tried }
}

/** Shares of the material to try when the shape itself is made lighter. */
export const SHAPE_SHARES = [0.7, 0.6, 0.5, 0.4, 0.3, 0.2] as const

/**
 * The smallest share of the material that keeps the reserve, found by halving:
 * less material carries less. Each candidate is solved in full by `solve`, which
 * gives `null` when there is no such shape and `undefined` when it was stopped.
 */
export async function lightestShape<T extends { reserve: number }>(
  target: number,
  solve: (share: number) => Promise<T | null | undefined>,
): Promise<{ best: T | null; tried: T[] } | undefined> {
  const tried: T[] = []
  let best: T | null = null
  let low = 0,
    high = SHAPE_SHARES.length - 1
  while (low <= high) {
    const middle = (low + high) >> 1
    const result = await solve(SHAPE_SHARES[middle]!)
    if (result === undefined) return undefined
    if (result) tried.push(result)
    if (result && result.reserve >= target) {
      best = result
      low = middle + 1
    } else high = middle - 1
  }
  return { best, tried }
}

/** How many times the loads may grow before the part breaks or folds, over all load cases. */
export function strengthReserve(results: readonly SolidStrengthResult[]): number {
  return Math.min(...results.map(r => Math.min(1 / r.levels[1].maxUse, r.buckling.factor ?? Infinity)))
}

function distanceToTriangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3): number {
  const sub = (x: Vec3, y: Vec3): Vec3 => [x[0] - y[0], x[1] - y[1], x[2] - y[2]]
  const dot = (x: Vec3, y: Vec3) => x[0] * y[0] + x[1] * y[1] + x[2] * y[2]
  const toSegment = (s: Vec3, e: Vec3) => {
    const d = sub(e, s),
      t = Math.min(1, Math.max(0, dot(sub(p, s), d) / (dot(d, d) || 1)))
    return Math.hypot(p[0] - s[0] - t * d[0], p[1] - s[1] - t * d[1], p[2] - s[2] - t * d[2])
  }
  const u = sub(b, a),
    v = sub(c, a),
    w = sub(p, a)
  const uu = dot(u, u),
    uv = dot(u, v),
    vv = dot(v, v),
    area = uu * vv - uv * uv
  if (area > 0) {
    const s = (vv * dot(w, u) - uv * dot(w, v)) / area,
      t = (uu * dot(w, v) - uv * dot(w, u)) / area
    if (s >= 0 && t >= 0 && s + t <= 1)
      return Math.hypot(...([0, 1, 2].map(k => w[k]! - s * u[k]! - t * v[k]!) as Vec3))
  }
  return Math.min(toSegment(a, b), toSegment(b, c), toSegment(c, a))
}

/**
 * Worst case at each surface point over load cases solved on one mesh.
 * Two cells around the fixed and loaded faces are rated apart: there the ideal
 * clamp makes the stress grow with every refinement.
 */
export function strengthEnvelope(
  results: readonly SolidStrengthResult[],
  body: StrengthSurface,
  contactTriangles: readonly number[],
): StrengthEnvelope {
  const first = results[0]
  if (!first) throw Error('At least one load case is needed.')
  const { positions, indices } = first.field
  for (const { field } of results)
    if (field.positions.length !== positions.length || field.positions.some((x, i) => x !== positions[i]))
      throw Error('The load cases were solved on different meshes.')
  const count = first.field.use.length,
    governing = new Array<number>(count).fill(0),
    use = first.field.use.slice()
  results.forEach(({ field }, loadCase) =>
    field.use.forEach((share, i) => {
      if (share > use[i]!) {
        use[i] = share
        governing[i] = loadCase
      }
    }),
  )
  const displacements = Array.from({ length: 3 * count }, (_, i) => {
    return results[governing[Math.floor(i / 3)]!]!.field.displacements[i]!
  })
  const zoneMm = 2 * first.levels[1].cellMm
  const corner = (v: number): Vec3 => [0, 1, 2].map(k => body.positions[3 * v + k]!) as Vec3
  const triangles = [...new Set(contactTriangles)].map(
    t => [0, 1, 2].map(k => corner(body.indices[3 * t + k]!)) as [Vec3, Vec3, Vec3],
  )
  const at = (i: number): Vec3 => [positions[3 * i]!, positions[3 * i + 1]!, positions[3 * i + 2]!]
  const contact = use.map((_, i) => {
    const p = at(i)
    return triangles.some(([a, b, c]) => distanceToTriangle(p, a, b, c) <= zoneMm)
  })
  const low: Vec3 = [Infinity, Infinity, Infinity],
    high: Vec3 = [-Infinity, -Infinity, -Infinity]
  positions.forEach((x, i) => {
    const k = (i % 3) as 0 | 1 | 2
    low[k] = Math.min(low[k], x)
    high[k] = Math.max(high[k], x)
  })
  const apart = Math.max(zoneMm, Math.hypot(high[0] - low[0], high[1] - low[1], high[2] - low[2]) / 8)
  const spots: WeakSpot[] = []
  const order = use.map((_, i) => i).filter(i => !contact[i])
  order.sort((a, b) => use[b]! - use[a]!)
  for (const i of order) {
    if (spots.length === SPOTS) break
    const p = at(i)
    if (spots.every(s => Math.hypot(p[0] - s.pointMm[0], p[1] - s.pointMm[1], p[2] - s.pointMm[2]) > apart))
      spots.push({ pointMm: p, use: use[i]!, loadCase: governing[i]! })
  }
  return {
    field: { positions, indices, displacements, use },
    governing,
    contact,
    zoneMm,
    spots,
    contactUse: use.reduce((most, share, i) => (contact[i] ? Math.max(most, share) : most), 0),
  }
}
