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

export type SolidStepExportScope = 'body' | 'assembly' | 'original'

/** One mismatch between the imported source graph and what a geometry export writes. */
export interface SolidStepExportLoss {
  code: 'shared-definition' | 'assembly-structure' | 'other-bodies' | 'source-metadata'
  /** Source occurrences or bodies involved in the loss. */
  count?: number
  /** Source definitions that would be flattened into independent bodies. */
  definitions?: number
  /** Import-time metadata losses that this writer cannot restore. */
  metadataLoss?: string[]
}

/** Preflight shown before a Solid STEP export confirms an explicit geometry copy. */
export interface SolidStepExportPreview {
  scope: SolidStepExportScope
  losses: SolidStepExportLoss[]
  /** The confirmed export writes a geometry copy; it never replaces the stored original. */
  copyGeometry: boolean
  /** The saved original document/model stays untouched by body or assembly export. */
  preservesOriginal: true
}

/**
 * Compare the imported source graph with what the requested export can write.
 * An imported shared definition linked as Solid instances is written back as
 * one shared STEP definition; a flat copy or single-body export still loses
 * that structure. A verbatim retained AP242 original is never rewritten.
 */
export function previewSolidStepExport(
  document: DirectDocument,
  scope: SolidStepExportScope,
  selectedBodyId?: string,
): SolidStepExportPreview {
  const report = document.interchange?.step
  const losses: SolidStepExportLoss[] = []
  if (!report) return { scope, losses, copyGeometry: false, preservesOriginal: true }
  const originalVerbatim = report.route === 'retained-ap242-brep' && report.retained
  if (scope === 'original' && originalVerbatim) {
    return { scope, losses, copyGeometry: false, preservesOriginal: true }
  }
  const occurrences = report.occurrenceIdentities.length
  const definitions = report.definitionIdentities.length
  const assemblyUses = report.productHierarchy.filter(entry => entry.startsWith('assembly-use:')).length
  // Linked instances or placed groups are the only structure the assembly writer
  // can turn back into assembly occurrences and shared definitions.
  const linkedOccurrences = document.bodies.filter(body => body.instance).length
  const placedGroups = document.groups?.filter(group => Array.isArray(group.matrix)).length ?? 0
  const carriesAssembly = linkedOccurrences > 0 || placedGroups > 1
  const sharedDefinition = definitions > 0 && occurrences > definitions
  // A linked instance or placed group carries the shared definition back into
  // the assembly writer; otherwise the source graph is flattened into copies.
  const flattensDefinition = scope === 'body' || scope === 'original' || !carriesAssembly
  if (sharedDefinition && flattensDefinition) {
    losses.push({ code: 'shared-definition', count: occurrences, definitions })
  }
  const lostAssembly = (occurrences > 1 || assemblyUses > 0) && !carriesAssembly
  if (lostAssembly) losses.push({ code: 'assembly-structure', count: occurrences || assemblyUses })
  if (scope === 'body') {
    const otherBodies = Math.max(0, document.bodies.length - (selectedBodyId ? 1 : 0))
    if (otherBodies > 0) losses.push({ code: 'other-bodies', count: otherBodies })
  }
  if (!originalVerbatim && report.metadataLoss.length > 0) {
    losses.push({ code: 'source-metadata', metadataLoss: [...report.metadataLoss] })
  }
  return { scope, losses, copyGeometry: losses.length > 0, preservesOriginal: true }
}

export async function exportSolidStepOriginal() {
  await warmGeometryKernel()
  const stored = await loadProjectStepModel()
  if (!stored) throw Error('No saved AP242 original. Import a retained STEP model first.')
  return exportRetainedStepForWorkbench(stored.model, stored.document).text
}

/** Export the selected body's current B-rep, independent of the retained source file. */
export function exportSolidStepCurrent(body: DirectBody, units?: DocumentLengthUnit, signal?: AbortSignal) {
  const { brep, exactFullRound } = body
  return stepExport(
    { scope: 'body', body: { ...(brep && { brep }), ...(exactFullRound && { exactFullRound }) }, units },
    signal,
  )
}
