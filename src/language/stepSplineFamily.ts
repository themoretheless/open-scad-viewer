import { scanStepPart21 } from './parserInputBudgets'
import type { StepSplineSet } from '../kernel/cadStepSplines'

/** A routing hint only. Leave curve-bounded sheets and retained bodies on
 * the topology-aware route. Ignore entity names inside strings and comments. */
export function splineFamily(text: string): StepSplineSet['kind'] | null {
  if (!/GEOMETRICALLY_BOUNDED_(WIREFRAME|SURFACE)_SHAPE_REPRESENTATION/i.test(text)) return null
  const types = new Set(scanStepPart21(text).entities.map(e => e.type))
  if (types.has('GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION') && types.has('GEOMETRIC_CURVE_SET'))
    return 'curves'
  if (types.has('GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION') && types.has('RECTANGULAR_TRIMMED_SURFACE'))
    return 'surfaces'
  return null
}
