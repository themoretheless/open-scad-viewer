import type { DrawingJournal } from './drawingThreads'
import { stepExport } from './retainedCadClient'
import type { DocumentLengthUnit } from '../app/documentUnits'
import {
  importStepForWorkbench,
  importLargeStepAssembly,
  exportRetainedStepForWorkbench,
  type StepCapabilityReport,
} from './cadStepRouting'
import { GROUPS_DROPPED, stepAssemblyParts } from './solidStepAssemblyImport'
import { stringifyMeshJson } from '../exchange/meshJson'
import { loadProjectStepModel, saveProjectStepFile, saveProjectStepModel } from './cadStepIndexedDb'
import { parseDirectDocument, type DirectBody, type DirectDocument } from '../app/directModeling'
import { importedThreads } from './importedThreads'
import { warmGeometryKernel } from './geometry/kernel'

/** An assembly beyond the size of one model opens by its parts; its original is the file itself. */
function importParts(text: string, document: DirectDocument) {
  try {
    const imported = importStepForWorkbench(text)
    return { imported, parts: stepAssemblyParts(imported, document) }
  } catch (refusal) {
    if ((refusal as { code?: string }).code !== 'BREP_RESOURCE_LIMIT') throw refusal
    const imported = importLargeStepAssembly(text)
    const parts = imported && stepAssemblyParts(imported, document)
    if (!parts) throw refusal
    delete imported.retainedModel
    return { imported, parts }
  }
}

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
    return { ...(await appendStepSplines(snapshot, text, family, signal)), originalFile: false }
  }
  const { imported, parts } = importParts(text, snapshot)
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
  const large = !imported.retainedModel && !imported.report.retained && parts !== undefined
  const originalFile = large && (await saveProjectStepFile(text))
  return { document, report: imported.report, originalFile, selected: imported.bodies[0]?.id ?? '' }
}

/** Prefix of the kernel note about open shells beside the bodies; the number of faces follows. */
const SHEETS_LEFT_OUT = 'geometry.sheet_faces_left_out:'

/** What the import added, in Russian and in English. */
export function stepImportNotice(
  before: DirectDocument,
  {
    document,
    report,
    originalFile,
  }: {
    document: DirectDocument
    originalFile?: boolean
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
  const sheets = report.metadataLoss?.find(note => note.startsWith(SHEETS_LEFT_OUT))?.slice(SHEETS_LEFT_OUT.length)
  if (sheets) {
    ru.push(`не перенесено граней отдельных поверхностей — ${sheets}`)
    en.push(`faces of separate surfaces left out: ${sheets}`)
  }
  const refit = report.trimRepairs?.filter(repair => repair.action.startsWith('refit')).length ?? 0
  const repaired = (report.trimRepairs?.length ?? 0) - refit
  if (repaired) {
    ru.push(`исправлено границ граней — ${repaired}`)
    en.push(`face boundaries repaired: ${repaired}`)
  }
  if (refit) {
    ru.push(`файл грубее заявленной точности, рёбер и вершин пересчитано по граням — ${refit}`)
    en.push(`the file is less accurate than it declares, edges and vertices recomputed from their faces: ${refit}`)
  }
  if (report.retained === false && report.sceneTree) {
    ru.push('сборка велика для одной модели, поэтому открыта по деталям')
    en.push('the assembly is too large for one model, so it opened by its parts')
    if (!originalFile) {
      ru.push('оригинал не сохранён')
      en.push('the original is not saved')
    }
  }
  if (report.retained || originalFile) {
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
  if (stored.version === 3) return stored.text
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
