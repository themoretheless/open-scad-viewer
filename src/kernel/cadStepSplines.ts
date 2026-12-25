import { preflightStepInput } from '../language/parserInputBudgets'
import { callGeometryRust } from './geometry/kernel'
import type { NurbsCurve } from './nurbsCurve'
import type { NurbsSurface } from './nurbsSurface'

/** Millimetre coordinates, dimensionless weights and the original active knot domains.
 * Patches have no topology or implicit trim. */
export type StepSplineSet = { kind: 'curves'; curves: NurbsCurve[] } | { kind: 'surfaces'; surfaces: NurbsSurface[] }
export interface StepSplineReport {
  protocol: 'AP203' | 'AP214' | 'AP242'
  kind: StepSplineSet['kind']
  count: number
  controlPoints: number
  mmPerUnit: number
  uncertaintyMm: number | null
  solid: false
}

export function exportStepSplines(
  geometry: StepSplineSet,
  units: 'mm' | 'cm' | 'm' | 'in' = 'mm',
  toleranceMm = 1e-7,
): { text: string; report: StepSplineReport } {
  return callGeometryRust('nurbs_export_step_splines', { geometry, units, toleranceMm })
}

export interface StepSplineImport {
  geometry: StepSplineSet
  report: StepSplineReport
  /** One directed [u1, u2, v1, v2] basis interval per patch, empty for curves.
   * Add the lower bound of each pair to map zero-based STEP trim coordinates
   * into the oriented, increasing knot domain of the returned surface. */
  basisWindows: Array<[number, number, number, number]>
}

export function importStepSplines(text: string): StepSplineImport {
  preflightStepInput(text)
  return callGeometryRust('nurbs_import_step_splines', { text })
}
