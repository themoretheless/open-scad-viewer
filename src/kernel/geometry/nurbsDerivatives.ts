import { callGeometryRust } from './kernel'
import type { NurbsCurve } from '../nurbsCurve'
import type { NurbsSurface } from '../nurbsSurface'

export type NurbsLimit = 'left' | 'right' | 'auto'
export interface ChartSample {
  u: number
  v: number
  sideU?: NurbsLimit
  sideV?: NurbsLimit
}
type Triple = [number, number, number]
export type DerivativeQuery =
  | { kind: 'curve'; curve: NurbsCurve; samples: { u: number; side?: NurbsLimit }[]; order: number }
  | { kind: 'surface'; surface: NurbsSurface; samples: ChartSample[]; order: number }
  | { kind: 'normals'; surface: NurbsSurface; samples: ChartSample[] }
export type DerivativeResult =
  | { kind: 'curve'; values: number[][][] }
  | { kind: 'surface'; values: Triple[][][] }
  | { kind: 'normals'; values: (Triple | null)[] }

/** Mixed partials use values[sample][du][dv]. The triangle du+dv<=order
 * includes the position. A normal is null where the chart is singular. */
export function evaluateNurbsDerivatives<T extends DerivativeQuery>(
  query: T,
): Extract<DerivativeResult, { kind: T['kind'] }> {
  const { result } = callGeometryRust<{ result: DerivativeResult }>('nurbs_derivatives', { query })
  if (result.kind !== query.kind || result.values.length !== query.samples.length)
    throw Error('Invalid NURBS derivative reply')
  return result as Extract<DerivativeResult, { kind: T['kind'] }>
}
