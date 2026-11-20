/**
 * Host driver for the kernel's unified long-job protocol.
 *
 * `start` returns a job handle without doing the heavy work, `step(handle,
 * budget)` advances at most `budget` cooperative units (one pairwise Boolean,
 * one render batch) and returns progress or the result, and `cancel(handle)`
 * frees every unfinished allocation. The driver awaits `checkpoint` before
 * every step; in the geometry Worker that checkpoint yields to the message
 * loop and throws once a cancel message has arrived, so cancellation is
 * observed within one step and the Worker itself is never replaced.
 */
import { copyBuffer } from './bufferTransport'
import type { TopoId } from '../../core/topologyLineage'
import type { CircularRimWallOptions, NurbsBrep } from './brep/core'
import { GeometryKernelError, callGeometryRust, decodeNurbsResult, kernelRuntime } from './kernel'
import { copyRenderMesh, renderMeshInKernel, type KernelRenderMesh } from './meshAnalysis'

type MeshJobKind = 'mesh-boolean' | 'render-prepare'
export type KernelJobKind = MeshJobKind | 'circular-rim-seams' | 'circular-rim-application'

export interface CircularRimSeamAudit {
  seamCount: number
  withinTolerance: number
  flatSeams: number
  unresolvedEdges: number[]
}

export interface CircularRimRecipe {
  source: NurbsBrep
  sourceBodyId: TopoId
  edgeIds: TopoId[]
  setback: number
}

interface CircularRimApplicationEvidence {
  wallIntervalMm: [number, number] | null
  curvatureUpperPerMm: number | null
  seams: CircularRimSeamAudit | null
  rootJoins: number
}

export type CircularRimApplication =
  | { status: 'unproven'; evidence: CircularRimApplicationEvidence }
  | {
      status: 'proven'
      evidence: CircularRimApplicationEvidence
      sourceBodyId: TopoId
      edgeIds: TopoId[]
      model: NurbsBrep
      display: NurbsBrep
    }

export interface KernelJobProgress {
  readonly kind: KernelJobKind
  readonly done: number
  readonly total: number
  /** Cooperative units polled so far, including the completing one. */
  readonly steps: number
}

export type KernelJobCheckpoint = (progress: KernelJobProgress | null) => Promise<void>

type CompleteKernelJob =
  | { state: 'complete'; kind: MeshJobKind; result: number; steps: number }
  | { state: 'complete'; kind: 'circular-rim-seams'; result: CircularRimSeamAudit; steps: number }
  | { state: 'complete'; kind: 'circular-rim-application'; result: CircularRimApplication; steps: number }

type KernelJobStep =
  | { state: 'pending'; kind: KernelJobKind; done: number; total: number; steps: number }
  | CompleteKernelJob

export const KERNEL_BOOLEAN_OPERATIONS = Object.freeze({ union: 0, difference: 1, intersection: 2 } as const)
export type KernelBooleanOperation = keyof typeof KERNEL_BOOLEAN_OPERATIONS

let latestProgress: KernelJobProgress | null = null

/** Most recent pending progress of any driven job, for liveness heartbeats. */
export function latestKernelJobProgress(): KernelJobProgress | null {
  return latestProgress
}

function isStep(value: unknown): value is KernelJobStep {
  if (!value || typeof value !== 'object') return false
  const step = value as Record<string, unknown>
  if (step.kind !== 'mesh-boolean' && step.kind !== 'render-prepare' &&
    step.kind !== 'circular-rim-seams' && step.kind !== 'circular-rim-application') return false
  if (!Number.isSafeInteger(step.steps)) return false
  if (step.state === 'complete') {
    if (step.kind === 'circular-rim-seams') return isCircularRimSeamAudit(step.result)
    if (step.kind === 'circular-rim-application') return isCircularRimApplication(step.result)
    return Number.isSafeInteger(step.result)
  }
  return step.state === 'pending' && Number.isSafeInteger(step.done) && Number.isSafeInteger(step.total)
}

export function isCircularRimApplicationEvidence(value: unknown): value is CircularRimApplicationEvidence {
  if (!value || typeof value !== 'object') return false
  const { wallIntervalMm, curvatureUpperPerMm, seams, rootJoins } = value as CircularRimApplicationEvidence
  if (!Number.isSafeInteger(rootJoins) || rootJoins < 0) return false
  if (wallIntervalMm !== null && (!Array.isArray(wallIntervalMm) || wallIntervalMm.length !== 2 ||
    !wallIntervalMm.every(Number.isFinite) || wallIntervalMm[0] < 0 || wallIntervalMm[1] < wallIntervalMm[0])) return false
  if (curvatureUpperPerMm !== null &&
    (!Number.isFinite(curvatureUpperPerMm) || curvatureUpperPerMm < 0 || curvatureUpperPerMm > 10)) return false
  return seams === null || isCircularRimSeamAudit(seams)
}

export function circularRimEvidenceProvesApplication(evidence: CircularRimApplicationEvidence): boolean {
  const { wallIntervalMm, curvatureUpperPerMm, seams } = evidence
  return !!wallIntervalMm && wallIntervalMm[0] > 0 && curvatureUpperPerMm !== null &&
    !!seams && seams.withinTolerance === seams.seamCount
}

function isCircularRimApplication(value: unknown): value is CircularRimApplication {
  if (!value || typeof value !== 'object') return false
  const result = value as CircularRimApplication
  if (!isCircularRimApplicationEvidence(result.evidence)) return false
  if (result.status === 'unproven') return true
  return result.status === 'proven' &&
    circularRimEvidenceProvesApplication(result.evidence) &&
    typeof result.sourceBodyId === 'string' && result.sourceBodyId.length > 0 &&
    Array.isArray(result.edgeIds) && result.edgeIds.length > 0 &&
    result.edgeIds.every(id => typeof id === 'string' && id.length > 0) &&
    new Set(result.edgeIds).size === result.edgeIds.length &&
    Array.isArray(result.model?.faces) && Array.isArray(result.display?.faces)
}

export function isCircularRimSeamAudit(value: unknown): value is CircularRimSeamAudit {
  if (!value || typeof value !== 'object') return false
  const { seamCount, withinTolerance, flatSeams, unresolvedEdges } = value as CircularRimSeamAudit
  return Number.isSafeInteger(seamCount) &&
    Number.isSafeInteger(withinTolerance) &&
    Number.isSafeInteger(flatSeams) &&
    flatSeams >= 0 && withinTolerance >= flatSeams &&
    Array.isArray(unresolvedEdges) &&
    unresolvedEdges.every(edge => Number.isSafeInteger(edge) && edge >= 0) &&
    seamCount > 0 && new Set(unresolvedEdges).size === unresolvedEdges.length &&
    seamCount === withinTolerance + unresolvedEdges.length
}

/**
 * Drive one started job to completion. The handle is cancelled on every exit
 * that does not consume it (checkpoint rejection, decode failure), so no
 * kernel scratch outlives an abandoned job.
 */
export async function driveKernelJob(
  start: () => number,
  checkpoint: KernelJobCheckpoint,
  budget = 1,
): Promise<CompleteKernelJob> {
  if (!Number.isInteger(budget) || budget < 1)
    throw new GeometryKernelError('GEOMETRY_INVALID_INPUT', 'Invalid kernel job budget')
  const { exports: wasm, takeResponse } = kernelRuntime()
  let job = start()
  let progress: KernelJobProgress | null = null
  try {
    for (;;) {
      await checkpoint(progress)
      const step = decodeNurbsResult<unknown>(takeResponse(wasm.abi_job_step(job, budget)))
      if (!isStep(step)) throw new GeometryKernelError('GEOMETRY_PROTOCOL', 'Malformed kernel job step')
      if (step.state === 'complete') {
        job = 0
        latestProgress = null
        return step
      }
      progress = Object.freeze({ kind: step.kind, done: step.done, total: step.total, steps: step.steps })
      latestProgress = progress
    }
  } catch (error) {
    // A failed step already consumed its job; cancelling a dead handle is a no-op.
    latestProgress = null
    throw error
  } finally {
    if (job) wasm.abi_job_cancel(job)
  }
}

/** Cooperative n-ary mesh Boolean; resolves to the new retained solid handle. */
export async function booleanSolidsCooperativelyInKernel(
  ids: readonly number[],
  operation: KernelBooleanOperation,
  checkpoint: KernelJobCheckpoint,
  budget = 1,
): Promise<number> {
  if (ids.length === 0 || ids.some(id => !Number.isInteger(id) || id < 1 || id > 0xffffffff)) {
    throw new GeometryKernelError('GEOMETRY_INVALID_INPUT', 'Invalid CAD handle')
  }
  const op = KERNEL_BOOLEAN_OPERATIONS[operation]
  if (op === undefined) throw new GeometryKernelError('GEOMETRY_INVALID_INPUT', 'Invalid Boolean operation')
  const { exports: wasm, takeResponse } = kernelRuntime()
  if (typeof wasm.abi_job_boolean_start !== 'function') {
    await checkpoint(null)
    return callGeometryRust<number>('cad', { action: 'combine', ids: [...ids], dimension: 3, operation })
  }
  const handles = new Uint32Array(ids)
  const complete = await driveKernelJob(
    () => {
      const ptr = copyBuffer(wasm, new Uint8Array(handles.buffer))
      try {
        return decodeNurbsResult<number>(takeResponse(wasm.abi_job_boolean_start(ptr, handles.length, op)))
      } finally {
        wasm.abi_free(ptr, handles.byteLength)
      }
    },
    checkpoint,
    budget,
  )
  if (complete.kind !== 'mesh-boolean')
    throw new GeometryKernelError('GEOMETRY_PROTOCOL', 'Unexpected Boolean job result')
  return complete.result
}

/** Cooperative counterpart of `renderMeshInKernel`; output is bit-identical. */
export async function renderMeshCooperativelyInKernel(
  id: number,
  creaseCosine: number,
  checkpoint: KernelJobCheckpoint,
  budget = 1,
): Promise<KernelRenderMesh> {
  if (!Number.isInteger(id) || id < 1 || id > 0xffffffff)
    throw new GeometryKernelError('GEOMETRY_INVALID_INPUT', 'Invalid CAD handle')
  if (!Number.isFinite(creaseCosine)) throw new GeometryKernelError('GEOMETRY_INVALID_INPUT', 'Invalid crease cosine')
  const { exports: wasm, memory, takeResponse } = kernelRuntime()
  if (typeof wasm.abi_job_render_start !== 'function') {
    await checkpoint(null)
    return renderMeshInKernel(id, creaseCosine)
  }
  const complete = await driveKernelJob(
    () => decodeNurbsResult<number>(takeResponse(wasm.abi_job_render_start(id, creaseCosine))),
    checkpoint,
    budget,
  )
  if (complete.kind !== 'render-prepare')
    throw new GeometryKernelError('GEOMETRY_PROTOCOL', 'Unexpected render job result')
  const { result: handle } = complete
  try {
    // Copied before any await: the view must not outlive a memory.grow.
    return copyRenderMesh(wasm, memory.buffer, handle)
  } finally {
    wasm.abi_array_free(handle)
  }
}

export async function auditCircularRimSeamsCooperatively(
  model: NurbsBrep,
  edges: number[],
  setback: number,
  checkpoint: KernelJobCheckpoint,
): Promise<CircularRimSeamAudit> {
  const complete = await driveKernelJob(
    () => callGeometryRust<number>('brep_nurbs_circular_rim_seams_start', {
      model, edges, setback, ranges: 16, cellsPerRange: 60_000,
    }),
    checkpoint,
  )
  if (complete.kind !== 'circular-rim-seams')
    throw new GeometryKernelError('GEOMETRY_PROTOCOL', 'Unexpected circular rim seam job result')
  return complete.result
}

export async function qualifyCircularRimApplication(
  recipe: CircularRimRecipe,
  { orientationRay, chordRay, refineToMm }: Omit<CircularRimWallOptions, 'maxSineSquared'>,
  checkpoint: KernelJobCheckpoint,
): Promise<CircularRimApplication> {
  const complete = await driveKernelJob(
    () => callGeometryRust<number>('brep_nurbs_circular_rim_application_start', {
      ...recipe, orientationRay, chordRay, refineToMm,
    }),
    checkpoint,
  )
  if (complete.kind !== 'circular-rim-application')
    throw new GeometryKernelError('GEOMETRY_PROTOCOL', 'Unexpected circular rim application result')
  const { result } = complete
  if (result.status === 'proven') {
    const expected = new Set(recipe.edgeIds)
    if (result.sourceBodyId !== recipe.sourceBodyId || result.edgeIds.length !== expected.size ||
      !result.edgeIds.every(id => expected.has(id)))
      throw new GeometryKernelError('GEOMETRY_PROTOCOL', 'The circular rim result belongs to another selection')
  }
  return result
}
