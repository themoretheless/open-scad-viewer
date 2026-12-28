import { preflightStepInput } from '../language/parserInputBudgets'
import { callGeometryRust } from './geometry/kernel'

export const toleranceKinds = [
  'ANGULARITY_TOLERANCE',
  'CIRCULAR_RUNOUT_TOLERANCE',
  'ROUNDNESS_TOLERANCE',
  'COAXIALITY_TOLERANCE',
  'CONCENTRICITY_TOLERANCE',
  'CYLINDRICITY_TOLERANCE',
  'FLATNESS_TOLERANCE',
  'PARALLELISM_TOLERANCE',
  'PERPENDICULARITY_TOLERANCE',
  'POSITION_TOLERANCE',
  'LINE_PROFILE_TOLERANCE',
  'SURFACE_PROFILE_TOLERANCE',
  'STRAIGHTNESS_TOLERANCE',
  'SYMMETRY_TOLERANCE',
  'TOTAL_RUNOUT_TOLERANCE',
] as const
export type StepToleranceKind = (typeof toleranceKinds)[number]
export interface StepDatumInput {
  label: string
  faceId: string
}
export interface StepToleranceInput {
  name: string
  kind: StepToleranceKind
  faceId: string
  magnitudeMm: number
  /** Primary, secondary, tertiary in this order. */
  datums: StepDatumInput[]
}
type Point = [number, number, number]
export interface StepPmiLayout {
  entity: number
  anchorMm: Point
  frameOriginMm: Point
}
export type StepPmiRequest =
  | { action: 'read'; text: string }
  /** `shared`: read repeated parts of an assembly once, as its report was read. */
  | { action: 'annotate'; text: string; tolerances: StepToleranceInput[]; shared?: boolean }
  | { action: 'presentation'; text: string; layouts: StepPmiLayout[]; heightMm: number; shared?: boolean }
interface Entity {
  entity: number
}
interface Named extends Entity {
  name: string
  description: string
}
interface PmiNote {
  kind: string
  entity: number | null
  message: string
}
export interface StepTolerance extends Named {
  faceId: string
  shapeAspect: number
  kind: StepToleranceKind
  /** Length in millimetres, including angularity. */
  magnitude: number
  modifiers: string[]
  datumReferences: {
    precedence: string
    modifiers: string[]
    datums: (StepDatumInput & Entity & { featureEntity: number; modifiers: string[] })[]
  }[]
}
/** A named value that the author of the file gave to the faces of a shape aspect. */
export type StepPmiAttribute = { name: string } & (
  { kind: 'text'; value: string } | { kind: 'number' | 'lengthMm'; value: number }
)
export interface StepPmiModel {
  schema: 'open-scad-viewer.step-pmi.v1'
  capability: 'step-ap242-semantic-pmi/1'
  tolerances: StepTolerance[]
  datumFeatures: (StepDatumInput & Entity & { datumEntity: number | null; shapeAspect: number })[]
  shapeAspects: (Named & {
    faceId: string | null
    candidateFaceIds: string[]
    relatedAspects: number[]
    /** Absent in replies of kernels before v230. */
    attributes?: StepPmiAttribute[]
  })[]
  shapeAspectRelationships: (Named & { related: number; relating: number })[]
  shapeAspectToFace: Record<string, string>
  diagnostics: PmiNote[]
  presentationPolylines: { sourceEntity: number; semanticEntity: number | null; points: Point[]; role: string }[]
}
export interface StepPmiReport {
  schema: 'step-bound-pmi/1'
  graphIdentity: string
  status: 'semantic' | 'empty' | 'presentation-only' | 'unresolved'
  units: 'mm'
  faceIds: string[]
  pmi: StepPmiModel | null
  error: PmiNote | null
  permitsTopologyChange: false
}
export interface StepPmiResult {
  report: StepPmiReport
  text: string | null
}

/** Preserves the complete input graph. The report describes the returned
 * document, or the input when reading. No conformance measurement is made. */
export function stepPmi(request: StepPmiRequest): StepPmiResult {
  preflightStepInput(request.text)
  return callGeometryRust('brep_step_pmi', request)
}
