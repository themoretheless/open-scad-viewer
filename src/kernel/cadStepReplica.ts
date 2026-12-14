import { callGeometryRust } from './geometry/kernel'
import { preflightStepInput } from '../language/parserInputBudgets'

export interface DirectStepDiagnostic {
  code: string
  severity: 'info' | 'warning'
  entityId?: number | null
  message: string
}
export interface DirectStepSchemaDiagnostic {
  code: string
  severity: 'warning'
  schema: string | null
  message: string
}
export interface DirectStepLod0Face {
  entityId: number
  coordinatesEntityId: number
  geometricLink: number | null
  name: string
  vertexStart: number
  vertexCount: number
  triangleStart: number
  triangleCount: number
  normals: [number, number, number][]
}
type StepReplicaKind = 'shell' | 'solid' | 'surface-set'
export interface DirectStepLod0Shell {
  /** Available on kernels with AP242 point/normal table support. */
  sourceKind?: StepReplicaKind
  linkedEntityId?: number | null
  faces?: DirectStepLod0Face[]
  shellEntityId: number
  name: string
  source: 'step-ap242-tessellated'
  cacheKey: string
  mesh: { positions: number[]; indices: number[] }
  triangleCount: number
  vertexCount: number
  bounds: { min: [number, number, number]; max: [number, number, number] } | null
  exactBrepEntityIds: number[]
  declaredTolerance: number | null
  drift: { status: string; hausdorffCertified: false; [key: string]: unknown }
  diagnostics: DirectStepDiagnostic[]
}
export interface DirectStepLod0Import {
  source: 'step-ap242-tessellated'
  cacheKey: string
  cacheReady: true
  requiresRetessellation: false
  exactGeometryAuthoritative: true
  lod0Shells: DirectStepLod0Shell[]
  exactBrepEntityIds: number[]
  diagnostics: DirectStepDiagnostic[]
  schemaDiagnostics: DirectStepSchemaDiagnostic[]
}
/** Decode baked AP242 tessellation as display-only LOD-0; exact B-rep remains authoritative. */
export const importDirectStepLod0 = (text: string): DirectStepLod0Import => {
  preflightStepInput(text)
  return callGeometryRust('brep_nurbs_import_step_lod0', { text })
}

export interface DirectStepLod0Replica {
  text: string
  sourceEntityId: number
  sourceKind: StepReplicaKind
  triangleCount: number
  vertexCount: number
  units: 'mm'
  displayOnly: true
}
/** Write one unlinked AP242 display replica, without changing the exact model. */
export function exportDirectStepLod0(text: string, shellEntityId: number): DirectStepLod0Replica {
  preflightStepInput(text)
  return callGeometryRust('brep_nurbs_export_step_lod0', { text, shellEntityId })
}

export interface StepLod0HausdorffEstimate {
  method: 'two-sided-bvh-sampled-hausdorff-estimate'
  samplePattern: 'vertices-edge-midpoints-centroids'
  min: number
  max: number
  mean: number
  rms: number
  sampleCount: number
  certified: false
  limitation: string
}
/** Finite two-sided BVH observations in model units; never a certified Hausdorff bound. */
export const estimateDirectStepLod0Hausdorff = (
  exactMesh: DirectStepLod0Shell['mesh'],
  lod0Mesh: DirectStepLod0Shell['mesh'],
): StepLod0HausdorffEstimate => callGeometryRust('brep_nurbs_step_lod0_hausdorff_estimate', { exactMesh, lod0Mesh })
