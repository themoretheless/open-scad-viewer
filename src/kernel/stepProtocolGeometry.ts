import { callGeometryRust } from './geometry/kernel'
import { kernelPart } from './geometry/kernelWatch'
import { displayImportedBrep, type NurbsBrep } from './geometry/brep'
import type { CadTrimRepair, StepIdentityReport } from './cadAnalyticStep'
import type { RoutedStepImport, StepCapabilityReport, StepRoute } from './cadStepRouting'
import type { AttachedStepScene } from './cadNurbsStep'
import { uncheckedStepConformance } from './cadStepConformance'
import { splitSharedStepBodies } from './stepSharedOccurrences'

export type RetainedRoute = 'retained-ap203-brep' | 'retained-ap214-brep' | 'retained-ap242-brep'
type GeometryRoute = Exclude<RetainedRoute, 'retained-ap242-brep'>

/** Reading the exact model takes this part of the way of an import; the rest goes to its display. */
export const STEP_READ = 0.85

export function retainedRoute(schemas: string[]): RetainedRoute {
  if (schemas.some(s => s.startsWith('AP242'))) return 'retained-ap242-brep'
  if (schemas.some(s => s.startsWith('CONFIG_CONTROL_DESIGN') || s.startsWith('AP203'))) return 'retained-ap203-brep'
  if (schemas.some(s => s.startsWith('AUTOMOTIVE_DESIGN') || s.startsWith('AP214'))) return 'retained-ap214-brep'
  return 'retained-ap242-brep'
}

function protocol(route: StepRoute) {
  return route === 'retained-ap203-brep' ? 'AP203' : route === 'retained-ap214-brep' ? 'AP214' : 'AP242'
}
export const retainedName = (route: StepRoute) => `Retained ${protocol(route)} STEP`

interface ImportedGeometry {
  scene?: AttachedStepScene | null
  pmi?: RoutedStepImport['pmi']
  model: NurbsBrep
  report: {
    protocol: string
    identity: StepIdentityReport
    trimRepairs: CadTrimRepair[]
    definitionIdentities: string[]
    occurrenceIdentities: string[]
    productHierarchy: string[]
    metadataLoss: string[]
    ignoredEntities: string[]
    externalReferences: string[]
  }
}

const capabilityReport = (
  route: RetainedRoute,
  report: ImportedGeometry['report'],
  retained: boolean,
): StepCapabilityReport => ({
  route,
  retained,
  trimRepairs: report.trimRepairs,
  refusalBoundary: ['configuration and product semantics', 'presentation metadata', 'unresolved external references'],
  identityLoss: report.identity.preserved ? [] : ['STEP topology assigned local identifiers'],
  metadataLoss: report.metadataLoss,
  ignoredEntities: report.ignoredEntities ?? [],
  definitionIdentities: report.definitionIdentities,
  occurrenceIdentities: report.occurrenceIdentities,
  productHierarchy: report.productHierarchy,
  externalReferences: [],
  semanticConformance: uncheckedStepConformance(),
})

/**
 * An assembly too large for one model: each repeated part is built once and the product tree
 * names it from every occurrence, so the model alone must never be shown as the whole file.
 */
export function importSharedStepAssembly(text: string, route: RetainedRoute) {
  const { model, report, scene, pmi } = callGeometryRust<ImportedGeometry>('brep_exchange_import', {
    format: 'step',
    text,
    maxCells: 1_000_000,
    scene: true,
    shared: true,
  })
  if (report.protocol !== protocol(route)) throw Error('STEP geometry protocol differs from the header.')
  if (report.externalReferences.length) throw Error('STEP geometry contains unresolved external references.')
  return { model, scene: scene ?? null, pmi, report: capabilityReport(route, report, false) }
}

/** Called after Part 21 size checks. The native reader is authoritative for
 * schema selection. No AP242 relationship document is built from AP203/214. */
export function importProtocolGeometry(
  text: string,
  route: GeometryRoute,
): RoutedStepImport & { scene: AttachedStepScene | null } {
  const { model, report, scene } = kernelPart(0, STEP_READ, () =>
    callGeometryRust<ImportedGeometry>('brep_exchange_import', {
      format: 'step',
      text,
      maxCells: 1_000_000,
      scene: true,
    }),
  )
  if (report.protocol !== protocol(route)) throw Error('STEP geometry protocol differs from the header.')
  if (report.externalReferences.length) throw Error('STEP geometry contains unresolved external references.')
  const name = retainedName(route)
  const bodies = kernelPart(STEP_READ, 1, () => {
    const shared = splitSharedStepBodies(model, report, name)
    if (shared) return shared
    const { positions, indices, topologyFaceIds } = displayImportedBrep(model)
    return [
      {
        id: crypto.randomUUID(),
        name,
        brep: model,
        mesh: { positions, indices, ...(topologyFaceIds?.length ? { topologyFaceIds } : {}) },
      },
    ]
  })
  return {
    scene: scene ?? null,
    retainedModel: model,
    bodies,
    report: capabilityReport(route, report, true),
  }
}
