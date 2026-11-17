import { importStepForWorkbench, exportRetainedStepForWorkbench } from './cadStepRouting'
import { stringifyMeshJson } from '../exchange/meshJson'
import {loadProjectStepModel, saveProjectStepModel} from './cadStepIndexedDb'
import {parseDirectDocument, type DirectBody, type DirectDocument} from '../app/directModeling'
import {warmGeometryKernel} from './geometry/kernel'
import {hasActiveBrepIntervals} from './geometry/brep/core'

/** Validate the complete addition before replacing the independently retained original. */
export async function prepareSolidStepImport(text: string, current: DirectDocument) {
  const snapshot = structuredClone(current)
  await warmGeometryKernel()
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
export async function exportSolidStepOriginal() {
  await warmGeometryKernel()
  const stored = await loadProjectStepModel()
  if (!stored) throw Error('No saved AP242 original. Import a retained STEP model first.')
  return exportRetainedStepForWorkbench(stored.model, stored.document).text
}

/** Export the selected body's current B-rep, independent of the retained source file. */
export async function exportSolidStepCurrent(body: DirectBody) {
  if (!body.brep) throw Error('Current STEP export requires an exact B-rep body. Export this mesh as STL or OBJ.')
  const model = structuredClone(body.brep)
  await warmGeometryKernel()
  const {exportActiveStep,exportDirectStepV9}=await import('./cadNurbsStep')
  return (hasActiveBrepIntervals(model) ? exportActiveStep(model) : exportDirectStepV9(model)).text
}
