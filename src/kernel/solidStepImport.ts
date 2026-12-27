import { parseDirectDocument, type DirectDocument } from '../app/directModeling'
import { stringifyMeshJson } from '../exchange/meshJson'
import { splineFamily } from '../language/stepSplineFamily'
import { saveProjectStepFile, saveProjectStepModel } from './cadStepIndexedDb'
import { importLargeStepAssembly, importStepForWorkbench, type StepCapabilityReport } from './cadStepRouting'
import { importStepSplines, type StepSplineImport, type StepSplineReport, type StepSplineSet } from './cadStepSplines'
import { warmGeometryKernel } from './geometry/kernel'
import { kernelPart } from './geometry/kernelWatch'
import { importedThreads } from './importedThreads'
import { stepAssemblyParts } from './solidStepAssemblyImport'

export interface SolidStepImport {
  document: DirectDocument
  /** The first of the added objects. */
  selected: string
  report:
    | StepCapabilityReport
    | (StepSplineReport &
        Pick<StepSplineImport, 'basisWindows'> & {
          route: 'nurbs-splines'
          retained: false
          occurrenceIdentities: string[]
        })
  /** The file itself was saved, because its model is too large for that. */
  originalFile: boolean
}

/** Ends of the parts of the way, by the time that they take on parts with hundreds of faces. */
const READ = 0.93,
  CHECKED = 0.96
/** An assembly is read as a whole and then shown by its parts. */
const WHOLE = 0.75
const MAX_SPLINES = 128

/** An assembly beyond the size of one model opens by its parts; its original is the file itself. */
function importParts(text: string, document: DirectDocument) {
  try {
    const imported = kernelPart(0, WHOLE, () => importStepForWorkbench(text))
    return { imported, parts: kernelPart(WHOLE, 1, () => stepAssemblyParts(imported, document)) }
  } catch (refusal) {
    if ((refusal as { code?: string }).code !== 'BREP_RESOURCE_LIMIT') throw refusal
    const imported = kernelPart(0, WHOLE, () => importLargeStepAssembly(text))
    const parts = imported && kernelPart(WHOLE, 1, () => stepAssemblyParts(imported, document))
    if (!parts) throw refusal
    delete imported.retainedModel
    return { imported, parts }
  }
}

/** Never replaces the retained original and never makes solids of loose patches. */
function appendSplines(current: DirectDocument, text: string, family: StepSplineSet['kind']): SolidStepImport {
  const { geometry, report, basisWindows } = importStepSplines(text)
  if (geometry.kind !== family) throw Error('STEP geometry kind changed during import')
  const curves = current.curves ?? [],
    surfaces = current.surfaces ?? []
  if (curves.length + surfaces.length + report.count > MAX_SPLINES) throw Error('Solid NURBS object limit exceeded.')
  const taken = new Set(
    [...current.sketches, ...current.bodies, ...curves, ...surfaces, ...(current.sourceBodies ?? [])].map(x => x.id),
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
  const next = { ...current, [family]: [...(current[family] ?? []), ...additions] }
  return {
    document: parseDirectDocument(stringifyMeshJson(next)),
    selected: additions[0]!.id,
    report: { ...report, basisWindows, route: 'nurbs-splines', retained: false, occurrenceIdentities: [] },
    originalFile: false,
  }
}

/** The document with the contents of a STEP file added. The addition is checked as a whole before the file
 * replaces the original that the project keeps; with `keepOriginal: false` the project keeps the one it has. */
export async function prepareSolidStepImport(
  text: string,
  current: DirectDocument,
  { keepOriginal = true }: { keepOriginal?: boolean | undefined } = {},
): Promise<SolidStepImport> {
  await warmGeometryKernel()
  const family = splineFamily(text)
  if (family) return appendSplines(current, text, family)
  const { imported, parts } = kernelPart(0, READ, () => importParts(text, current))
  if (parts) {
    imported.bodies = parts.bodies
    imported.report.metadataLoss.push(...parts.notes)
  }
  for (const body of imported.bodies) {
    const threads = body.brep && !body.instance ? importedThreads(imported.pmi, body.brep) : undefined
    if (threads) body.importedThreads = threads
  }
  const document = kernelPart(READ, CHECKED, () =>
    parseDirectDocument(
      stringifyMeshJson({
        ...current,
        bodies: [...current.bodies, ...imported.bodies],
        ...(parts?.groups.length ? { groups: [...(current.groups ?? []), ...parts.groups] } : {}),
        interchange: { ...current.interchange, step: imported.report },
      }),
    ),
  )
  const { retainedModel, retainedDocument, report } = imported,
    selected = imported.bodies[0]?.id ?? ''
  if (!keepOriginal) return { document, report, originalFile: false, selected }
  if (retainedModel) await kernelPart(CHECKED, 1, () => saveProjectStepModel(retainedModel, report, retainedDocument))
  const large = !retainedModel && !report.retained && parts !== undefined
  const originalFile = large && (await saveProjectStepFile(text))
  return { document, report, originalFile, selected }
}
