import { splineSelection } from '../app/directSplineSelection'
export { splineFamily } from '../language/stepSplineFamily'
import { parseDirectDocument, type DirectDocument } from '../app/directModeling'
import { stringifyMeshJson } from '../exchange/meshJson'
import type { StepSplineSet } from './cadStepSplines'
import { importStepSplinesInWorker, stepExport } from './retainedCadClient'

export function exportSolidSplines(doc: DirectDocument, ids: readonly string[], signal?: AbortSignal) {
  const geometry = splineSelection(doc, ids)
  if (!geometry) throw Error('Select only 3D NURBS curves or only NURBS surfaces.')
  return stepExport({ scope: 'splines', geometry, units: doc.units ?? 'mm' }, signal)
}

/** Never overwrite the retained original or synthesize solids from loose patches.
 * The caller publishes the validated addition as one undoable transaction. */
export async function appendStepSplines(
  snapshot: DirectDocument,
  text: string,
  family: StepSplineSet['kind'],
  signal?: AbortSignal,
) {
  const { geometry, report, basisWindows } = await importStepSplinesInWorker(text, family, signal)
  signal?.throwIfAborted()
  const curves = snapshot.curves ?? [],
    surfaces = snapshot.surfaces ?? []
  if (curves.length + surfaces.length + report.count > 128) throw Error('Solid NURBS object limit exceeded.')
  const taken = new Set(
    [...snapshot.sketches, ...snapshot.bodies, ...curves, ...surfaces, ...(snapshot.sourceBodies ?? [])].map(x => x.id),
  )
  let index = 0
  function identity() {
    let id: string
    do {
      id = 'step-' + family + '-' + ++index
    } while (taken.has(id))
    taken.add(id)
    return { id, name: 'STEP ' + (family === 'curves' ? 'curve ' : 'surface ') + index }
  }
  const additions =
    geometry.kind === 'curves'
      ? geometry.curves.map(curve => ({ ...identity(), curve }))
      : geometry.surfaces.map(surface => ({ ...identity(), surface, segmentsU: 24, segmentsV: 24 }))
  const next = { ...snapshot, [family]: [...(snapshot[family] ?? []), ...additions] }
  const document = parseDirectDocument(stringifyMeshJson(next))
  return {
    document,
    selected: additions[0]!.id,
    report: {
      ...report,
      basisWindows,
      route: 'nurbs-splines' as const,
      retained: false as const,
      occurrenceIdentities: [] as string[],
    },
  }
}
