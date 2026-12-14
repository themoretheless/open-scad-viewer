import type { DirectDocument } from './directModeling'
import type { StepSplineSet } from '../kernel/cadStepSplines'

/** Preserve selection order. A heterogeneous selection cannot be sent as one set. */
export function splineSelection(doc: DirectDocument, ids: readonly string[]): StepSplineSet | null {
  if (!ids.length || new Set(ids).size !== ids.length) return null
  const curves = ids.flatMap(id => doc.curves?.filter(c => c.id === id).map(c => c.curve) ?? [])
  if (curves.length === ids.length && curves.every(c => c.controlPoints[0]?.length === 3))
    return { kind: 'curves', curves }
  const surfaces = ids.flatMap(id => doc.surfaces?.filter(s => s.id === id).map(s => s.surface) ?? [])
  return surfaces.length === ids.length ? { kind: 'surfaces', surfaces } : null
}
