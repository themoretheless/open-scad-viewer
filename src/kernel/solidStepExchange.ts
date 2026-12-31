import type { DrawingJournal } from './drawingThreads'
import { stepExport } from './retainedCadClient'
import type { DocumentLengthUnit } from '../app/documentUnits'
import { exportRetainedStepForWorkbench, type StepCapabilityReport } from './cadStepRouting'
import { GROUPS_DROPPED } from './solidStepAssemblyImport'
import { loadProjectStepModel } from './cadStepIndexedDb'
import type { DirectBody, DirectDocument } from '../app/directModeling'
import { warmGeometryKernel } from './geometry/kernel'

/** Prefix of the kernel note about open shells beside the bodies; the number of faces follows. */
const SHEETS_LEFT_OUT = 'geometry.sheet_faces_left_out:'

/** Whether the read bodies have the volume, area and centroid that the author of the file states. */
function statedMass(report: Partial<Pick<StepCapabilityReport, 'sceneTree'>>): [ru: string, en: string] | undefined {
  const product = report.sceneTree?.products.find(product => product.validationCompared)
  if (!product) return
  const wrong = product.validationDiagnostics.find(row => row.property !== 'centroid')
  if (wrong) {
    const [stated, own] = [wrong.declared, wrong.computed].map(value => Number(value.toPrecision(6)))
    return wrong.property === 'volume'
      ? [
          `в файле заявлен объём ${stated} мм³, у тела ${own} мм³`,
          `the file states a volume of ${stated} mm³, the body has ${own} mm³`,
        ]
      : [
          `в файле заявлена площадь ${stated} мм², у тела ${own} мм²`,
          `the file states an area of ${stated} mm², the body has ${own} mm²`,
        ]
  }
  if (product.validationDiagnostics.length)
    return ['центр масс не там, где заявлено в файле', 'the centre of mass is not where the file states it']
  const { volumeMm3, surfaceAreaMm2, centroidMm } = product.validation
  const names: [ru: string, en: string][] = []
  if (volumeMm3 != null) names.push(['объём', 'volume'])
  if (surfaceAreaMm2 != null) names.push(['площадь', 'area'])
  if (centroidMm) names.push(['центр масс', 'centre of mass'])
  const list = (index: 0 | 1, and: string) =>
    names
      .map(name => name[index])
      .join(', ')
      .replace(/, ([^,]*)$/, ` ${and} $1`)
  return [`${list(0, 'и')}: как заявлено в файле`, `${list(1, 'and')}: as the file states`]
}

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
  const mass = statedMass(report)
  if (mass) {
    ru.push(mass[0])
    en.push(mass[1])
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
