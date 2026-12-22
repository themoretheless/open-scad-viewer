import { cadCandidateActive } from './cadCandidate'
import { stepExport } from './retainedCadClient'
import type { DocumentLengthUnit } from '../app/documentUnits'
import { importStepForWorkbench, exportRetainedStepForWorkbench } from './cadStepRouting'
import { stringifyMeshJson } from '../exchange/meshJson'
import { loadProjectStepModel, saveProjectStepModel } from './cadStepIndexedDb'
import { parseDirectDocument, type DirectBody, type DirectDocument } from '../app/directModeling'
import { warmGeometryKernel } from './geometry/kernel'

/** Validate the complete addition before replacing the independently retained original. */
export async function prepareSolidStepImport(
  text: string,
  current: DirectDocument,
  signal?: AbortSignal,
  onSpline?: () => void,
) {
  signal?.throwIfAborted()
  const snapshot = structuredClone(current)
  await warmGeometryKernel()
  signal?.throwIfAborted()
  if (cadCandidateActive) {
    const { splineFamily, appendStepSplines } = await import('./solidStepSplines')
    const family = splineFamily(text)
    signal?.throwIfAborted()
    if (family) {
      onSpline?.()
      return appendStepSplines(snapshot, text, family, signal)
    }
  }
  const imported = importStepForWorkbench(text)
  const document = parseDirectDocument(
    stringifyMeshJson({
      ...snapshot,
      bodies: [...snapshot.bodies, ...imported.bodies],
      interchange: { ...snapshot.interchange, step: imported.report },
    }),
  )
  if (imported.retainedModel) {
    await saveProjectStepModel(imported.retainedModel, imported.report, imported.retainedDocument)
  }
  return { document, report: imported.report, selected: imported.bodies[0]?.id ?? '' }
}

/** Export the saved original, never imply that later Solid edits update its assembly graph. */
export async function exportSolidStepOriginal(units?: DocumentLengthUnit) {
  await warmGeometryKernel()
  const stored = await loadProjectStepModel()
  if (!stored) throw Error('No saved AP242 original. Import a retained STEP model first.')
  return exportRetainedStepForWorkbench(stored.model, stored.document, units).text
}

/** Export the selected body's current B-rep, independent of the retained source file. */
export function exportSolidStepCurrent(body: DirectBody, units?: DocumentLengthUnit, signal?: AbortSignal) {
  const { brep, exactFullRound } = body
  return stepExport(
    { scope: 'body', body: { ...(brep && { brep }), ...(exactFullRound && { exactFullRound }) }, units },
    signal,
  )
}
