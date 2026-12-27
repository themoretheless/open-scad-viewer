import { splineSelection } from '../app/directSplineSelection'
import type { DirectDocument } from '../app/directModeling'
import { stepExport } from './retainedCadClient'

export function exportSolidSplines(doc: DirectDocument, ids: readonly string[], signal?: AbortSignal) {
  const geometry = splineSelection(doc, ids)
  if (!geometry) throw Error('Select only 3D NURBS curves or only NURBS surfaces.')
  return stepExport({ scope: 'splines', geometry, units: doc.units ?? 'mm' }, signal)
}
