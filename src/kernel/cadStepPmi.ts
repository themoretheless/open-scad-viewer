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
/** The nominal value is measured on the body, so it cannot contradict it. */
export interface StepDimensionInput {
  kind: 'diameter' | 'radius' | 'distance' | 'angle'
  faceId: string
  /** The other end of a distance or an angle. */
  toFaceId: string | null
  /** The lowest and the highest deviation, millimetres or degrees. */
  deviations: [number, number] | null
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
  | { action: 'dimension'; text: string; dimensions: StepDimensionInput[]; shared?: boolean }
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
  /** The first of `faceIds`. */
  faceId: string
  /** A hole may be two half cylinders. Absent in replies of kernels before v270. */
  faceIds?: string[]
  shapeAspect: number
  kind: StepToleranceKind
  /** Length in millimetres, including angularity. */
  magnitude: number
  modifiers: string[]
  datumReferences: {
    precedence: string
    modifiers: string[]
    /** Without a face when the file does not say which one carries the datum. */
    datums: ({ label: string; faceId: string | null; faceIds?: string[] } & Entity & {
        featureEntity: number
        modifiers: string[]
      })[]
  }[]
}
/** A size of one feature, or a distance or an angle between two. */
export interface StepDimension extends Entity {
  name: string
  unit: 'mm' | 'deg'
  /** Null when the file gives the two limits alone. */
  nominal: number | null
  lower: number | null
  upper: number | null
  /** A class such as "H7". */
  fit: string | null
  /** How the number is meant: "maximum", "theoretical", "auxiliary". */
  notes: string[]
  faceIds: string[]
  toFaceIds: string[] | null
}
/** A named value that the author of the file gave to the faces of a shape aspect. */
export type StepPmiAttribute = { name: string } & (
  { kind: 'text'; value: string } | { kind: 'number' | 'lengthMm'; value: number }
)
export interface StepPmiModel {
  schema: 'open-scad-viewer.step-pmi.v1'
  capability: 'step-ap242-semantic-pmi/1'
  tolerances: StepTolerance[]
  datumFeatures: (StepDatumInput &
    Entity & {
      datumEntity: number | null
      shapeAspect: number
      faceIds?: string[]
    })[]
  /** Absent in replies of kernels before v270. */
  dimensions?: StepDimension[]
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
