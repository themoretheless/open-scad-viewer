import type { NurbsSurface } from './nurbsSurface'
import { callNurbsRust } from './geometry/nurbs'

export interface SurfaceDeviationOptions {
  a: NurbsSurface
  b: NurbsSurface
  /** Parts along each direction, 1 to 8. */
  parts: number
  tolerance: number
}
/** One part of a surface against the other surface, in millimetres. */
export interface DeviationRegion {
  above: number
  below: number
  /** Points that lie beside the other surface, past its border. */
  aside: number
}
export interface DeviationWay {
  regions: DeviationRegion[][]
  largest: number
  rms: number
  points: number
  at: [[number, number, number], [number, number, number]]
  uv: [number, number]
}
export interface SurfaceDeviation {
  there: DeviationWay
  back: DeviationWay
  /** Measured at points: between them the surfaces may differ more. */
  continuousBound: false
}

/** From A to B and back: one way alone misses what only one of them has. */
export function measureSurfaceDeviation(options: SurfaceDeviationOptions): SurfaceDeviation {
  return callNurbsRust('surface_deviation_regions', options)
}

const size = (x: unknown): x is number => typeof x === 'number' && Number.isFinite(x) && x >= 0
const place = (x: unknown, n: number) => Array.isArray(x) && x.length === n && x.every(Number.isFinite)
function validWay(value: unknown, parts: number): value is DeviationWay {
  const way = value as DeviationWay | null
  return (
    !!way &&
    size(way.largest) &&
    size(way.rms) &&
    way.rms <= way.largest * (1 + 1e-9) &&
    way.points === (4 * parts + 1) ** 2 &&
    Array.isArray(way.at) &&
    way.at.length === 2 &&
    way.at.every(p => place(p, 3)) &&
    place(way.uv, 2) &&
    Array.isArray(way.regions) &&
    way.regions.length === parts &&
    way.regions.every(
      row =>
        Array.isArray(row) &&
        row.length === parts &&
        row.every(
          r =>
            size(r?.above) &&
            size(r.below) &&
            Math.max(r.above, r.below) <= way.largest &&
            Number.isSafeInteger(r.aside) &&
            r.aside >= 0 &&
            r.aside <= 25,
        ),
    )
  )
}
export function validSurfaceDeviation(parts: number, value: unknown): value is SurfaceDeviation {
  const r = value as SurfaceDeviation | null
  return !!r && r.continuousBound === false && validWay(r.there, parts) && validWay(r.back, parts)
}
