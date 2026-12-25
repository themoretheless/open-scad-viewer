import { scanStepPart21 } from './parserInputBudgets'
import type { StepSplineSet } from '../kernel/cadStepSplines'

const EXACT_BODIES = ['ADVANCED_FACE', 'MANIFOLD_SOLID_BREP', 'BREP_WITH_VOIDS']

/** A routing hint only. Leave curve-bounded sheets and retained bodies on
 * the topology-aware route: many translators put centre lines and tolerance
 * marks beside the body as a wireframe. Ignore entity names inside strings and comments. */
export function splineFamily(text: string): StepSplineSet['kind'] | null {
  if (!/GEOMETRICALLY_BOUNDED_(WIREFRAME|SURFACE)_SHAPE_REPRESENTATION/i.test(text)) return null
  const types = new Set(scanStepPart21(text).entities.map(e => e.type))
  if (EXACT_BODIES.some(type => types.has(type))) return null
  if (types.has('GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION') && types.has('GEOMETRIC_CURVE_SET'))
    return 'curves'
  if (types.has('GEOMETRICALLY_BOUNDED_SURFACE_SHAPE_REPRESENTATION') && types.has('RECTANGULAR_TRIMMED_SURFACE'))
    return 'surfaces'
  return null
}
