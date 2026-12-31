import type { SurfaceMap, SurfaceProbe } from '../kernel/geometry/brep/surfaceValues'
import type { CpuOrbitFace } from '../render/cpuOrbitScene'

type Point = [number, number, number]
export type SurfaceQuantity = 'curvature' | 'slope'
export type SurfaceRange = [number, number]
type Values = { low: number | null; high: number | null; slopeDeg: number | null }

export const SURFACE_BANDS = 16
/** The stronger of both curvatures with its sign, or the slope. */
export function surfaceQuantity(at: Values, quantity: SurfaceQuantity): number | null {
  if (quantity === 'slope') return at.slopeDeg
  if (at.low === null || at.high === null) return null
  return Math.abs(at.low) > Math.abs(at.high) ? at.low : at.high
}
const valuesAt = (map: SurfaceMap, slot: number): Values => ({
  low: map.low[slot]!,
  high: map.high[slot]!,
  slopeDeg: map.slopesDeg[slot]!,
})
/** Least and largest number on the map, the same distance from zero for a curvature. */
export function surfaceRange(map: SurfaceMap, quantity: SurfaceQuantity): SurfaceRange {
  if (quantity === 'slope') return [-90, 90]
  let most = 0
  for (let slot = 0; slot < map.low.length; slot++)
    most = Math.max(most, Math.abs(surfaceQuantity(valuesAt(map, slot), quantity) ?? 0))
  return most > 1e-9 ? [-most, most] : [-1, 1]
}
/** Band of a number; beyond the range the last one, `null` without a number. */
export function surfaceBand(value: number | null, [from, to]: SurfaceRange): number | null {
  if (value === null || !(to > from)) return null
  return Math.min(SURFACE_BANDS - 1, Math.max(0, Math.floor(((value - from) / (to - from)) * SURFACE_BANDS)))
}
/** Blue below, grey in the middle, orange above; no number is violet. */
export function surfaceColor(band: number | null, lightness = 55): string {
  if (band === null) return `hsl(285 60% ${lightness}%)`
  const part = (2 * band) / (SURFACE_BANDS - 1) - 1
  return `hsl(${part < 0 ? 212 : 28} ${Math.round(12 + 78 * Math.abs(part))}% ${lightness}%)`
}
/** Triangles of the map in the colours of their middles. */
export function surfaceMapFaces(map: SurfaceMap, quantity: SurfaceQuantity, range: SurfaceRange): CpuOrbitFace[] {
  const corner = (slot: number): Point => [
    map.positions[slot * 3]!,
    map.positions[slot * 3 + 1]!,
    map.positions[slot * 3 + 2]!,
  ]
  return map.faces.flatMap((_, triangle) => {
    const slots = map.indices.slice(triangle * 3, triangle * 3 + 3)
    const [a, b, c] = slots.map(corner) as [Point, Point, Point]
    const u = b.map((x, k) => x - a[k]!)
    const v = c.map((x, k) => x - a[k]!)
    const n = [u[1]! * v[2]! - u[2]! * v[1]!, u[2]! * v[0]! - u[0]! * v[2]!, u[0]! * v[1]! - u[1]! * v[0]!]
    const size = Math.hypot(n[0]!, n[1]!, n[2]!)
    if (!(size > 0)) return []
    const known = slots.flatMap(slot => surfaceQuantity(valuesAt(map, slot), quantity) ?? [])
    const band = surfaceBand(known.length ? known.reduce((sum, x) => sum + x, 0) / known.length : null, range)
    return {
      vertices: [a, b, c],
      normal: n.map(x => x / size),
      opacity: 1,
      stroke: false,
      cull: true,
      style: String(band),
      color: (shade: number) => surfaceColor(band, shade),
    }
  })
}
type Project = (point: number[]) => readonly number[]
/** The point of a triangle of the map under a place on the screen. */
export function surfaceMapPoint(map: SurfaceMap, triangle: number, at: readonly number[], project: Project): Point {
  const corners = [0, 1, 2].map(k => {
    const slot = map.indices[triangle * 3 + k]!
    return map.positions.slice(slot * 3, slot * 3 + 3)
  })
  const [a, b, c] = corners.map(project) as [number[], number[], number[]]
  const area = (p: readonly number[], q: readonly number[], r: readonly number[]) =>
    (q[0]! - p[0]!) * (r[1]! - p[1]!) - (q[1]! - p[1]!) * (r[0]! - p[0]!)
  const whole = area(a, b, c)
  const parts = whole ? [area(at, b, c) / whole, area(a, at, c) / whole, area(a, b, at) / whole] : [1, 0, 0]
  return [0, 1, 2].map(k => corners.reduce((sum, p, i) => sum + p[k]! * parts[i]!, 0)) as Point
}
export type { SurfaceMap, SurfaceProbe }
