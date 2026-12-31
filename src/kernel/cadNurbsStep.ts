/**
 * Freeform NURBS STEP peer.
 * - `nurbs-step-bicubic-face/1` — untrimmed open face
 * - `nurbs-step-trimmed-bicubic/1` — trimmed open face (outer + hole)
 * - `nurbs-step-solid/1` — closed freeform cuboid / bump / cavity solid
 * Constructor analytic STEP stays in `cadAnalyticStep.ts`.
 * Faceted STEP stays in `cadStep.ts`.
 */
import type { StepFaceAttributes } from './stepThreads'
import { callGeometryRust as callGeometryKernel } from './geometry/kernel'
import type { DocumentLengthUnit } from '../app/documentUnits'
import { preflightStepInput } from '../language/parserInputBudgets'

function callGeometryRust<T>(operation: string, payload: Record<string, unknown>): T {
  if (operation.includes('_import_') && typeof payload.text === 'string') preflightStepInput(payload.text)
  return callGeometryKernel<T>(operation, payload)
}
import type { NurbsBrep } from './geometry/brep'
import type {
  AnalyticStepCertificate,
  AnalyticStepExport,
  AnalyticStepExportV2,
  AnalyticStepImport,
  AnalyticStepImportV2,
  StepIdentityReport,
} from './cadAnalyticStep'

export type {
  AnalyticStepCertificate,
  AnalyticStepExport,
  AnalyticStepExportV2,
  AnalyticStepImport,
  AnalyticStepImportV2,
  StepIdentityReport,
}

const FACETED_BREP_RE = /\bFACETED_BREP\s*\(/i
const ADVANCED_FACE_RE = /\bADVANCED_FACE\s*\(/i
const MANIFOLD_OR_VOIDS_RE = /\b(?:MANIFOLD_SOLID_BREP|BREP_WITH_VOIDS)\s*\(/i
const STEP_V3_REFUSE_RE = /\b(FACETED_BREP|TESSELLATED_|CSG_SOLID|OPEN_SHELL)\b/i
const STEP_V4_REFUSE_RE = /\b(FACETED_BREP|TESSELLATED_|CSG_SOLID|OPEN_SHELL|EXTERNALLY_DEFINED_)\b/i
const STEP_V9_REFUSE_RE = /\b(FACETED_BREP|TESSELLATED_|CSG_SOLID|CONSTRUCTIVE_SOLID_GEOMETRY_REPRESENTATION)\b/i

/** Export a bicubic open-face B-rep as B_SPLINE STEP (open shell). */
export function exportNurbsStepFreeform(model: NurbsBrep): AnalyticStepExport {
  return callGeometryRust('brep_nurbs_export_step_freeform', { model })
}

/**
 * Import freeform bicubic open-face STEP.
 * Refuses MANIFOLD_SOLID_BREP, FACETED-only, STL/OBJ, constructor graphs without B_SPLINE.
 */
export function importNurbsStepFreeform(text: string): AnalyticStepImport {
  if (FACETED_BREP_RE.test(text) && !ADVANCED_FACE_RE.test(text)) {
    throw new Error('Freeform NURBS STEP importer refuses FACETED_BREP; use importFacetedStep from cadStep.ts')
  }
  if (MANIFOLD_OR_VOIDS_RE.test(text)) {
    throw new Error(
      'nurbs-step-bicubic-face/1 refuses MANIFOLD_SOLID_BREP; use importNurbsStepSolid or importAnalyticStep',
    )
  }
  return callGeometryRust('brep_nurbs_import_step_freeform', { text })
}

/** Export trimmed bicubic open face (FACE_OUTER_BOUND + FACE_BOUND + OPEN_SHELL). */
export function exportNurbsStepTrimmed(model: NurbsBrep): AnalyticStepExport {
  return callGeometryRust('brep_nurbs_export_step_trimmed', { model })
}

/** Import trimmed bicubic open-face STEP; refuses solids. */
export function importNurbsStepTrimmed(text: string): AnalyticStepImport {
  if (MANIFOLD_OR_VOIDS_RE.test(text)) {
    throw new Error('nurbs-step-trimmed-bicubic/1 refuses MANIFOLD_SOLID_BREP; use importNurbsStepSolid')
  }
  return callGeometryRust('brep_nurbs_import_step_trimmed', { text })
}

/** Export freeform closed solid (MANIFOLD_SOLID_BREP / BREP_WITH_VOIDS + B_SPLINE faces). */
export function exportNurbsStepSolid(model: NurbsBrep): AnalyticStepExport {
  return callGeometryRust('brep_nurbs_export_step_solid', { model })
}

/** Import freeform solid STEP (cuboid / bump / planar cavity). */
export function importNurbsStepSolid(text: string): AnalyticStepImport {
  if (FACETED_BREP_RE.test(text) && !ADVANCED_FACE_RE.test(text)) {
    throw new Error('Freeform NURBS solid importer refuses FACETED_BREP; use importFacetedStep from cadStep.ts')
  }
  return callGeometryRust('brep_nurbs_import_step_solid', { text })
}

/** `step-interchange/2` freeform solid export; admits multiple bodies and one void per body. */
export function exportNurbsStepSolidV2(model: NurbsBrep): AnalyticStepExportV2 {
  return callGeometryRust('brep_nurbs_export_step_solid_v2', { model })
}

/** Strict successor import with SI, placement, pcurve and identity reporting. */
export function importNurbsStepSolidV2(text: string): AnalyticStepImportV2 {
  if (FACETED_BREP_RE.test(text) && !ADVANCED_FACE_RE.test(text)) {
    throw new Error('Freeform NURBS solid importer refuses FACETED_BREP; use importFacetedStep from cadStep.ts')
  }
  return callGeometryRust('brep_nurbs_import_step_solid_v2', { text })
}

export interface DirectStepV3Report extends StepIdentityReport {
  trimRepairs?: import('./cadAnalyticStep').CadTrimRepair[]
  ignoredEntities: string[]
  instanceCount: number
  reachableCount: number
}

export interface DirectStepV3Export extends AnalyticStepExport {
  identity: StepIdentityReport
  trimRepairs?: import('./cadAnalyticStep').CadTrimRepair[]
  ignoredEntities: string[]
  instanceCount: number
  reachableCount: number
}

export interface DirectStepV3Import extends AnalyticStepImport {
  identity: StepIdentityReport
  trimRepairs?: import('./cadAnalyticStep').CadTrimRepair[]
  ignoredEntities: string[]
  instanceCount: number
  reachableCount: number
}

/** Direct bounded `step-interchange/3` export; never constructor/AABB recognition. */
export function exportDirectStepV3(model: NurbsBrep): DirectStepV3Export {
  return callGeometryRust('brep_nurbs_export_step_v3', { model })
}

/** Direct bounded `step-interchange/3` topology import with explicit identity reporting. */
export function importDirectStepV3(text: string): DirectStepV3Import {
  if (STEP_V3_REFUSE_RE.test(text)) {
    throw new Error('step-interchange/3 refuses faceted, tessellated, CSG, and open-shell roots')
  }
  return callGeometryRust('brep_nurbs_import_step_v3', { text })
}

export interface DirectStepV4Certificate extends Omit<AnalyticStepCertificate, 'capability'> {
  capability: 'step-interchange/4'
}
export interface DirectStepV4Export extends Omit<DirectStepV3Export, 'certificate'> {
  certificate: DirectStepV4Certificate
}
export interface DirectStepV4Import extends Omit<DirectStepV3Import, 'certificate'> {
  certificate: DirectStepV4Certificate
}

/** Direct `/4` successor export; retains `/3` graph identity and finite limits. */
export const exportDirectStepV4 = (model: NurbsBrep): DirectStepV4Export =>
  callGeometryRust('brep_nurbs_export_step_v4', { model })

/** `/4` additionally admits exact endpoint point selectors and finite rational analytic carriers. */
export function importDirectStepV4(text: string): DirectStepV4Import {
  if (STEP_V4_REFUSE_RE.test(text)) {
    throw new Error('step-interchange/4 refuses faceted, tessellated, CSG, open-shell, and external-reference roots')
  }
  return callGeometryRust('brep_nurbs_import_step_v4', { text })
}

export interface DirectStepV5Certificate extends Omit<AnalyticStepCertificate, 'capability'> {
  capability: 'step-interchange/5'
}
export interface DirectStepV5Export extends Omit<DirectStepV3Export, 'certificate'> {
  certificate: DirectStepV5Certificate
  metadataLoss: string[]
}
export interface DirectStepV5Import extends Omit<DirectStepV3Import, 'certificate'> {
  certificate: DirectStepV5Certificate
  metadataLoss: string[]
}

/** Standards-conformant AP242 retained B-rep successor. */
export const exportDirectStepV5 = (model: NurbsBrep): DirectStepV5Export =>
  callGeometryRust('brep_nurbs_export_step_v5', { model })

/** Strict selected-product AP242 import; never falls back to orphan units or bodies. */
export function importDirectStepV5(text: string): DirectStepV5Import {
  if (STEP_V4_REFUSE_RE.test(text)) {
    throw new Error('step-interchange/5 refuses faceted, tessellated, CSG, open-shell, and external-reference roots')
  }
  return callGeometryRust('brep_nurbs_import_step_v5', { text })
}

export interface DirectStepV6Certificate extends Omit<AnalyticStepCertificate, 'capability'> {
  capability: 'step-interchange/6'
}
export interface DirectStepV6Report {
  definitionIdentities: string[]
  occurrenceIdentities: string[]
  productHierarchy: string[]
  externalReferences: string[]
}
export interface DirectStepV6Export extends Omit<DirectStepV5Export, 'certificate'>, DirectStepV6Report {
  certificate: DirectStepV6Certificate
}
export interface DirectStepV6Import extends Omit<DirectStepV5Import, 'certificate'>, DirectStepV6Report {
  certificate: DirectStepV6Certificate
}

export const exportDirectStepV6 = (model: NurbsBrep): DirectStepV6Export =>
  callGeometryRust('brep_nurbs_export_step_v6', { model })

/** AP242 pole-safe, assembly-aware affine successor. External documents must be resolved explicitly first. */
export function importDirectStepV6(text: string): DirectStepV6Import {
  if (STEP_V3_REFUSE_RE.test(text)) {
    throw Error('step-interchange/6 refuses faceted, tessellated, CSG, and open-shell roots')
  }
  return callGeometryRust('brep_nurbs_import_step_v6', { text })
}

export interface DirectStepV7Certificate extends Omit<AnalyticStepCertificate, 'capability'> {
  capability: 'step-interchange/7'
}
export interface DirectStepV7Export extends Omit<DirectStepV6Export, 'certificate'> {
  certificate: DirectStepV7Certificate
}
export interface DirectStepV7Import extends Omit<DirectStepV6Import, 'certificate'> {
  certificate: DirectStepV7Certificate
}

export const exportDirectStepV7 = (model: NurbsBrep): DirectStepV7Export =>
  callGeometryRust('brep_nurbs_export_step_v7', { model })

/** `/7` keeps the native bounded direct graph separate from bundle validation and composition. */
export function importDirectStepV7(text: string): DirectStepV7Import {
  if (STEP_V3_REFUSE_RE.test(text)) {
    throw Error('step-interchange/7 refuses faceted, tessellated, CSG, and open-shell roots')
  }
  return callGeometryRust('brep_nurbs_import_step_v7', { text })
}

export interface DirectStepV8RegularityEvidence {
  carrier: 'cylinder' | 'cone' | 'sphere' | 'torus' | 'periodic-nurbs'
  parameterU: [number, number]
  parameterV: [number, number]
  liftedPeriods: [number, number]
  denominatorLowerBound: number
  jacobianLowerBound: number
  collapsedBoundaries: string[]
  regularOpenDomain: boolean
  identity: string
}
export interface DirectStepV8Certificate {
  capability: 'step-interchange/8'
  complete: true
  regularity: DirectStepV8RegularityEvidence[]
  senseLayers: string[]
  coupledSenseCases: 128
  notes: string[]
}
export interface DirectStepV8Export extends Omit<DirectStepV7Export, 'certificate'> {
  certificate: DirectStepV8Certificate
}
export interface DirectStepV8Import extends Omit<DirectStepV7Import, 'certificate'> {
  certificate: DirectStepV8Certificate
}
export const exportDirectStepV8 = (model: NurbsBrep): DirectStepV8Export =>
  callGeometryRust('brep_nurbs_export_step_v8', { model })
export function importDirectStepV8(text: string): DirectStepV8Import {
  if (STEP_V3_REFUSE_RE.test(text)) {
    throw Error('step-interchange/8 refuses faceted, tessellated, CSG, and open-shell roots')
  }
  return callGeometryRust('brep_nurbs_import_step_v8', { text })
}

export interface DirectStepV9Certificate extends Omit<DirectStepV8Certificate, 'capability'> {
  capability: 'step-interchange/9'
}
export interface DirectStepV9Export extends Omit<DirectStepV8Export, 'certificate'> {
  certificate: DirectStepV9Certificate
}
export interface DirectStepV9Import extends Omit<DirectStepV8Import, 'certificate'> {
  certificate: DirectStepV9Certificate
}
/** Append-only retained geometry-product closure. */
export function exportDirectStepV9(
  model: NurbsBrep,
  units: DocumentLengthUnit = 'mm',
  attributes: StepFaceAttributes[] = [],
): DirectStepV9Export {
  return callGeometryRust('brep_nurbs_export_step_v9', { model, units, attributes })
}
/** Export authored local solids once each, keeping their assembly-space placements. */
export function exportSharedStepAssembly(
  definitions: readonly NurbsBrep[],
  occurrences: readonly { definition: number; transform: readonly (readonly number[])[] }[],
  hierarchy?: {
    /** Parents precede children in `groups` when `groupParents` is given. */
    groups: string[]
    groupParents?: (number | null)[]
    groupPlacements?: number[][][]
    parents: (number | null)[]
    colours?: ({ name: string; rgb: [number, number, number] } | null)[]
  },
  units: DocumentLengthUnit = 'mm',
  /** For each definition. */
  attributes: StepFaceAttributes[][] = [],
): string {
  return callGeometryRust<{ text: string }>('brep_nurbs_export_shared_step', {
    definitions,
    occurrences,
    ...hierarchy,
    units,
    attributes,
  }).text
}
export function importDirectStepV9(text: string): DirectStepV9Import {
  if (STEP_V9_REFUSE_RE.test(text)) {
    throw Error('step-interchange/9 direct B-rep route refuses faceted, tessellated, and procedural/CSG product roots')
  }
  return callGeometryRust('brep_nurbs_import_step_v9', { text })
}

export interface DirectStepV10Document {
  trimRepairs?: import('./cadAnalyticStep').CadTrimRepair[]
  source: string
  graphIdentity: string
  definitionIdentities: string[]
  occurrenceIdentities: string[]
  productHierarchy: string[]
  operatorIdentities: string[]
  metadataLoss: string[]
  ignoredEntities?: string[]
}
/** The scene of a model that is already open; names and colours can fail on their own. */
export type AttachedStepScene = Pick<DirectStepSceneImport, 'sceneTree' | 'display'> | { error: string }
export interface DirectStepV10Import {
  scene?: AttachedStepScene | null
  pmi?: import('./cadStepPmi').StepPmiReport
  model: NurbsBrep
  document: DirectStepV10Document
  certificate: { capability: 'step-interchange/10'; complete: true; notes: string[] }
}
/** `/10` keeps the Part 21 relationship graph authoritative; `model` is an editing/preview projection. */
export const importDirectStepV10 = (text: string): DirectStepV10Import =>
  callGeometryRust('brep_nurbs_import_step_v10', { text })
/** The document with product names, colours and the assembly tree, from one build of the model. */
export const importDirectStepV10WithScene = (text: string): DirectStepV10Import =>
  callGeometryRust('brep_nurbs_import_step_v10', { text, scene: true })
export const exportDirectStepV10 = (
  document: DirectStepV10Document,
): { text: string; certificate: DirectStepV10Import['certificate'] } =>
  callGeometryRust('brep_nurbs_export_step_v10', { source: document.source, graphIdentity: document.graphIdentity })

export type StepRgba = [number, number, number, number]
export interface DirectStepDisplayStyle {
  rgba: StepRgba | null
  layers: string[]
}
export interface DirectStepValidationDiagnostic {
  code: string
  product: number
  property: 'volume' | 'surfaceArea' | 'centroid'
  declared: number
  computed: number
  absoluteError: number
  relativeError: number
  tolerance: number
}
export interface DirectStepSceneFace {
  faceIndex: number
  topologyFaceId: string
  display: DirectStepDisplayStyle
}
export interface DirectStepSceneBody {
  bodyIndex: number
  topologyBodyId: string
  display: DirectStepDisplayStyle
  faces: DirectStepSceneFace[]
}
export interface DirectStepSceneProduct {
  entity: number
  id: string
  name: string
  description: string
  shapeName: string | null
  appliedNames: string[]
  material: string | null
  densityKgPerM3: number | null
  /** What the author of the file states about the solids. */
  validation: { volumeMm3: number | null; surfaceAreaMm2: number | null; centroidMm?: [number, number, number] | null }
  /** The stated values were compared with the read body; `validationDiagnostics` lists what differs. */
  validationCompared?: boolean
  validationDiagnostics: DirectStepValidationDiagnostic[]
  display: DirectStepDisplayStyle
  bodies: DirectStepSceneBody[]
}
export interface DirectStepUnsupportedMetadata {
  code: string
  entity: number | null
  detail: string
}
/** One placed product of an assembly; parents precede children, the root comes first. */
export interface DirectStepAssemblyNode {
  parent: number | null
  productEntity: number | null
  id: string
  name: string
  /** Frame in the parent node, in millimetres. */
  placement: number[][]
  bodies: number[]
  /** The model holds these bodies where another occurrence of the part stands. */
  repeated?: boolean
  rgba: StepRgba | null
}
export interface DirectStepSceneTree {
  kind: 'stepScene'
  products: DirectStepSceneProduct[]
  /** Absent in reports saved before assemblies were read. */
  assembly?: DirectStepAssemblyNode[]
  unsupported: { presentation: DirectStepUnsupportedMetadata[]; xde: DirectStepUnsupportedMetadata[] }
}
export interface DirectStepDisplay {
  products: Array<{ productEntity: number; rgba: StepRgba | null; layers: string[] }>
  bodies: Array<{
    bodyIndex: number
    topologyBodyId: string
    productEntity: number | null
    rgba: StepRgba | null
    layers: string[]
  }>
  faces: Array<{
    faceIndex: number
    topologyFaceId: string
    bodyIndex: number
    productEntity: number | null
    rgba: StepRgba | null
    layers: string[]
  }>
}
export interface DirectStepSceneImport {
  model: NurbsBrep
  certificate: { capability: string; complete: boolean; notes: string[] }
  report: DirectStepV3Report & { metadataLoss: string[] }
  sceneTree: DirectStepSceneTree
  display: DirectStepDisplay
  mesh?: unknown
}
/** Exact model and XDE/presentation metadata; no mesh is tessellated by this wrapper. */
export const importDirectStepScene = (text: string): DirectStepSceneImport =>
  callGeometryRust('brep_nurbs_import_step_scene', { text })

export * from './cadStepReplica'
