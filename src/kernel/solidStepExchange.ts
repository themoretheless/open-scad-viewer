import type { DrawingJournal } from './drawingThreads'
import { stepExport } from './retainedCadClient'
import type { DocumentLengthUnit } from '../app/documentUnits'
import { importStepForWorkbench, exportRetainedStepForWorkbench, type StepCapabilityReport } from './cadStepRouting'
import { GROUPS_DROPPED, stepAssemblyParts } from './solidStepAssemblyImport'
import { stringifyMeshJson } from '../exchange/meshJson'
import { loadProjectStepModel, saveProjectStepModel } from './cadStepIndexedDb'
import { parseDirectDocument, type DirectBody, type DirectDocument } from '../app/directModeling'
import { importedThreads } from './importedThreads'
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
  const { splineFamily, appendStepSplines } = await import('./solidStepSplines')
  const family = splineFamily(text)
  signal?.throwIfAborted()
  if (family) {
    onSpline?.()
    return appendStepSplines(snapshot, text, family, signal)
  }
  const imported = importStepForWorkbench(text)
  const parts = stepAssemblyParts(imported, snapshot)
  if (parts) {
    imported.bodies = parts.bodies
    imported.report.metadataLoss.push(...parts.notes)
  }
  for (const body of imported.bodies) {
    const threads = body.brep && !body.instance ? importedThreads(imported.pmi, body.brep) : undefined
    if (threads) body.importedThreads = threads
  }
  const document = parseDirectDocument(
    stringifyMeshJson({
      ...snapshot,
      bodies: [...snapshot.bodies, ...imported.bodies],
      ...(parts?.groups.length ? { groups: [...(snapshot.groups ?? []), ...parts.groups] } : {}),
      interchange: { ...snapshot.interchange, step: imported.report },
    }),
  )
  if (imported.retainedModel) {
    await saveProjectStepModel(imported.retainedModel, imported.report, imported.retainedDocument)
  }
  return { document, report: imported.report, selected: imported.bodies[0]?.id ?? '' }
}

/** What the import added, in Russian and in English. */
export function stepImportNotice(
  before: DirectDocument,
  {
    document,
    report,
  }: {
    document: DirectDocument
    report: Partial<Omit<StepCapabilityReport, 'route'>> & { route?: string; count?: number }
  },
): [ru: string, en: string] {
  if (report.route === 'nurbs-splines')
    return [
      `Объектов NURBS импортировано — ${report.count}. Полюса доступны для редактирования.`,
      `Imported ${report.count} editable NURBS objects.`,
    ]
  const added = document.bodies.slice(before.bodies.length)
  if (!added.some(body => body.brep)) return ['STEP: сетка импортирована.', 'STEP: mesh imported.']
  const linked = added.filter(body => body.instance).length
  const groups = (document.groups?.length ?? 0) - (before.groups?.length ?? 0)
  const ru = [`STEP: тел — ${added.length}`]
  const en = [`STEP: bodies: ${added.length}`]
  if (linked) {
    ru.push(`из них связанных копий — ${linked}`)
    en.push(`linked copies among them: ${linked}`)
  }
  if (groups) {
    ru.push(`групп — ${groups}`)
    en.push(`groups: ${groups}`)
  }
  if (report.metadataLoss?.some(note => note.startsWith(GROUPS_DROPPED))) {
    ru.push('групп слишком много, они не перенесены')
    en.push('too many groups, they were left out')
  }
  if (report.trimRepairs?.length) {
    ru.push(`исправлено границ граней — ${report.trimRepairs.length}`)
    en.push(`face boundaries repaired: ${report.trimRepairs.length}`)
  }
  if (report.retained) {
    ru.push('оригинал сохранён')
    en.push('the original is saved')
  }
  return [ru.join(', ') + '.', en.join(', ') + '.']
}

/** Export the saved original, never imply that later Solid edits update its assembly graph. */
export async function exportSolidStepOriginal(units?: DocumentLengthUnit) {
  await warmGeometryKernel()
  const stored = await loadProjectStepModel()
  if (!stored) throw Error('No saved AP242 original. Import a retained STEP model first.')
  return exportRetainedStepForWorkbench(stored.model, stored.document, units).text
}

/** Export the selected body's current B-rep, independent of the retained source file. */
export function exportSolidStepCurrent(
  body: DirectBody,
  units?: DocumentLengthUnit,
  signal?: AbortSignal,
  journal?: DrawingJournal,
) {
  const { brep, exactFullRound } = body
  return stepExport(
    {
      scope: 'body',
      body: { ...(brep && { brep }), ...(exactFullRound && { exactFullRound }) },
      units,
      ...(journal && { journal }),
    },
    signal,
  )
}
