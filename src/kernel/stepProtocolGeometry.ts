import { callGeometryRust } from './geometry/kernel'
import { tessellateNurbsBrep, type NurbsBrep } from './geometry/brep'
import { cadCandidateActive } from './cadCandidate'
import type { CadTrimRepair, StepIdentityReport } from './cadAnalyticStep'
import type { RoutedStepImport, StepRoute } from './cadStepRouting'
import { uncheckedStepConformance } from './cadStepConformance'

export type RetainedRoute = 'retained-ap203-brep' | 'retained-ap214-brep' | 'retained-ap242-brep'
type GeometryRoute = Exclude<RetainedRoute, 'retained-ap242-brep'>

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
  model: NurbsBrep
  report: {
    protocol: string
    identity: StepIdentityReport
    trimRepairs: CadTrimRepair[]
    definitionIdentities: string[]
    occurrenceIdentities: string[]
    productHierarchy: string[]
    metadataLoss: string[]
    externalReferences: string[]
  }
}

/** Called after Part 21 size checks. The native reader is authoritative for
 * schema selection. No AP242 relationship document is built from AP203/214. */
export function importProtocolGeometry(text: string, route: GeometryRoute): RoutedStepImport {
  if (!cadCandidateActive) throw Error('Retained AP203 and AP214 geometry requires the CAD candidate.')
  const { model, report } = callGeometryRust<ImportedGeometry>('brep_exchange_import', {
    format: 'step',
    text,
    maxCells: 1_000_000,
  })
  if (report.protocol !== protocol(route)) throw Error('STEP geometry protocol differs from the header.')
  if (report.externalReferences.length) throw Error('STEP geometry contains unresolved external references.')
  const { positions, indices } = tessellateNurbsBrep(model, 8)
  return {
    retainedModel: model,
    bodies: [{ id: crypto.randomUUID(), name: retainedName(route), brep: model, mesh: { positions, indices } }],
    report: {
      route,
      retained: true,
      trimRepairs: report.trimRepairs,
      refusalBoundary: [
        'configuration and product semantics',
        'presentation metadata',
        'unresolved external references',
      ],
      identityLoss: report.identity.preserved ? [] : ['STEP topology assigned local identifiers'],
      metadataLoss: report.metadataLoss,
      definitionIdentities: report.definitionIdentities,
      occurrenceIdentities: report.occurrenceIdentities,
      productHierarchy: report.productHierarchy,
      externalReferences: [],
      semanticConformance: uncheckedStepConformance(),
    },
  }
}
