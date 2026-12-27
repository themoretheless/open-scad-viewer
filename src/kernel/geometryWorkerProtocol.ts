import type { GeometryPhaseTimings, GeometryQuality } from '../core/build'
import { type GeometryExecutionDescriptor } from '../core/geometryExecution'
import type { MeshData } from '../core/mesh'
import type { GeometryScene } from '../core/scene'
export {
  isGeometryEvaluationResultPayload,
  isGeometryWorkerRequest,
  isGeometryWorkerEvent,
} from './geometryWorkerProtocol/isGeometryEvaluationResultPayload'
export { materializeGeometryWorkerEvent } from './geometryWorkerProtocol/geometrySceneWire'

/**
 * Increment this when the worker wire format changes incompatibly. Keeping the
 * version in every message makes an old, cached worker fail visibly instead of
 * accidentally publishing data into a newer application state.
 */
export const GEOMETRY_WORKER_PROTOCOL_VERSION = 13 as const

export type GeometryWorkerProtocolVersion = typeof GEOMETRY_WORKER_PROTOCOL_VERSION
export type GeometryJobId = number
export type DocumentRevision = number

export type GeometryBuildPhase = 'queued' | 'initializing' | 'compiling' | 'serializing' | 'complete'
export type GeometryCancelReason = 'user' | 'superseded' | 'disposed' | 'worker-restart'

export interface GeometryBuildError {
  name: string
  message: string
  code?: string
  start?: number
  end?: number
  line?: number
  column?: number
  /** Project file of the position; absent for the built source itself. */
  path?: string
}

interface GeometryJobEnvelope {
  protocolVersion: GeometryWorkerProtocolVersion
  documentRevision: DocumentRevision
  jobId: GeometryJobId
  quality: GeometryQuality
  /** SHA-256 of the exact UTF-8 source bytes for this job. */
  sourceSha256: string
}

export interface GeometryBuildRequest extends GeometryJobEnvelope {
  acknowledgeSweepPreviews?: boolean
  selectionSurfaces?: boolean
  type: 'build'
  source: string
  /** Multi-file project context; `source` is the entrypoint's text. */
  project?: import('./geometryBuildEngine').GeometryProjectSources | undefined
}

export interface GeometryCancelRequest extends Omit<GeometryJobEnvelope, 'quality' | 'sourceSha256'> {
  type: 'cancel'
  reason: GeometryCancelReason
}

export interface GeometrySweepPreviewAcknowledgement extends GeometryJobEnvelope {
  type: 'sweep-preview-ack'
  nodeId: string
  sections: number
}
export type GeometryWorkerRequest = GeometryBuildRequest | GeometryCancelRequest | GeometrySweepPreviewAcknowledgement

export interface GeometryBuildAccepted extends GeometryJobEnvelope {
  status: 'accepted'
  phase: 'queued'
}

export interface GeometryBuildStarted extends GeometryJobEnvelope {
  status: 'started'
  phase: 'initializing' | 'compiling'
}

/** Progress of the kernel start/step/cancel job running inside a build. */
export interface GeometryKernelJobProgress {
  kind: 'mesh-boolean' | 'render-prepare'
  done: number
  total: number
  /** Cooperative units stepped so far; cancellation is observed between them. */
  steps: number
}

export interface GeometryBuildProgress extends GeometryJobEnvelope {
  status: 'progress'
  phase: GeometryBuildPhase
  /** Null means that the current kernel phase cannot report meaningful completion. */
  progress: number | null
  kernelJob?: GeometryKernelJobProgress
}

/** Display-only per-node sweep geometry, never an authoritative publication. */
export interface GeometrySweepPreview extends GeometryJobEnvelope {
  status: 'sweep-preview'
  phase: 'compiling'
  nodeId: string
  sections: number
  accepted: boolean
  continuousErrorUpper?: number
  /** Native whole-union proof status; previews may conservatively refuse. */
  continuousBound?: boolean
  /** Maximum for the certified subset of profiles, not the full boundary. */
  knownProfileErrorUpper?: number
  profileRegularityCertified?: boolean
  wallRegularityCertified?: boolean | null
  certifiedErrorUpper?: number | null
  endpointContourErrorUpper?: [number, number] | null
  frameTransportCertified?: boolean
  phaseResolved?: boolean
  sampledControlDeviation: number
  budget: number
  meshes: MeshData[]
}

export interface GeometryBuildSuccess extends GeometryJobEnvelope {
  status: 'succeeded'
  phase: 'complete'
  execution: GeometryExecutionDescriptor
  meshes: MeshData[]
  measurements?: import('../core/build').GeometryMeasurement[]
  operations?: import('../core/operationTree').OperationTree
  warnings: string[]
  warningCodes?: (string | null)[]
  volume: number
  surfaceArea: number
  /**
   * True iff quality-based reduction altered any evaluated value. A preview
   * result with reduced=false has full-equivalent authoritative outputs for
   * the same exact source under the current equivalence policy, so the
   * application may publish it as full and skip the rebuild.
   */
  reduced: boolean
  timings: GeometryPhaseTimings
  durationMs: number
}

/**
 * Wire form of a success. Shared tessellation crosses the boundary once as
 * `GeometryScene` assets referenced by entities; the host materializes the
 * eager `meshes` view with `materializeGeometryWorkerEvent` after validation.
 */
export interface GeometryBuildSuccessWire extends Omit<GeometryBuildSuccess, 'meshes'> {
  scene: GeometryScene
}

export interface GeometryBuildFailure extends GeometryJobEnvelope {
  status: 'failed'
  phase: GeometryBuildPhase
  /** Present once source routing selected an engine, even when execution failed. */
  execution?: GeometryExecutionDescriptor
  error: GeometryBuildError
  durationMs: number
}

export interface GeometryBuildCancelled extends GeometryJobEnvelope {
  status: 'cancelled'
  phase: GeometryBuildPhase
  execution?: GeometryExecutionDescriptor
  reason: GeometryCancelReason
  durationMs: number
}

export interface GeometryBuildStale extends GeometryJobEnvelope {
  status: 'stale'
  phase: GeometryBuildPhase
  execution?: GeometryExecutionDescriptor
  supersededBy?: {
    documentRevision: DocumentRevision
    jobId: GeometryJobId
  }
  durationMs: number
}

export type GeometryBuildTerminal =
  GeometryBuildSuccess | GeometryBuildFailure | GeometryBuildCancelled | GeometryBuildStale

export type GeometryWorkerEvent =
  GeometryBuildAccepted | GeometryBuildStarted | GeometryBuildProgress | GeometrySweepPreview | GeometryBuildTerminal

/** Events as posted by the Worker; only the success payload differs from the host view. */
export type GeometryWorkerWireEvent = Exclude<GeometryWorkerEvent, GeometryBuildSuccess> | GeometryBuildSuccessWire

export * from './geometryWorkerProtocol/limits'
