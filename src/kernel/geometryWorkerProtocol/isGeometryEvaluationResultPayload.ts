import { GEOMETRY_WORKER_PAYLOAD_LIMITS, GEOMETRY_WORKER_PROTOCOL_VERSION } from '../geometryWorkerProtocol'
import type {
  GeometryBuildRequest,
  GeometryCancelRequest,
  GeometryWorkerRequest,
  GeometryWorkerWireEvent,
} from '../geometryWorkerProtocol'
import { materializeWireScene } from './geometrySceneWire'
import { isExecutionDescriptor } from './executionDescriptor'
import { hasSafeSuccessPayload } from './evaluationResult'
export { isGeometryEvaluationResultPayload, hasSafeSuccessPayload } from './evaluationResult'
import { MAX_GEOMETRY_SOURCE_CHARACTERS } from '../../core/geometryExecution'
import {
  hasBoundedDataProperties,
  hasExactKeys,
  isBuildError,
  isCancelReason,
  isMeshData,
  isPhase,
  isPhaseTimings,
  isQuality,
  isRecord,
  optionalKey,
} from './isRecord'
import {
  isNonNegativeFiniteNumber,
  isNonNegativeSafeInteger,
  isWellFormedUnicode,
} from '../../core/workerPayloadPrimitives'
import { sha256Hex } from '../../core/sha256'

export function hasValidEventEnvelope(candidate: Record<string, unknown>): boolean {
  return (
    candidate.protocolVersion === GEOMETRY_WORKER_PROTOCOL_VERSION &&
    isNonNegativeSafeInteger(candidate.documentRevision) &&
    isNonNegativeSafeInteger(candidate.jobId) &&
    isQuality(candidate.quality) &&
    typeof candidate.sourceSha256 === 'string' &&
    /^[a-f0-9]{64}$/.test(candidate.sourceSha256) &&
    isPhase(candidate.phase)
  )
}

const MAX_PROJECT_FILES = 127
const MAX_PROJECT_LIBRARY_PATHS = 16
const MAX_PROJECT_PATH_CHARACTERS = 1_024

function isBoundedProjectPath(value: unknown): value is string {
  return (
    typeof value === 'string' &&
    value.length > 0 &&
    value.length <= MAX_PROJECT_PATH_CHARACTERS &&
    isWellFormedUnicode(value)
  )
}

/** Shape check only; path canonicalization and containment stay with the project VFS. */
function isGeometryProjectSources(value: unknown): boolean {
  if (!isRecord(value) || !hasExactKeys(value, ['entrypoint', 'files'], ['libraryPaths'])) return false
  const project = value as Record<string, unknown>
  if (!isBoundedProjectPath(project.entrypoint)) return false
  if (!Array.isArray(project.files) || project.files.length > MAX_PROJECT_FILES) return false
  let characters = 0
  for (const file of project.files as unknown[]) {
    if (!isRecord(file) || !hasExactKeys(file, ['path', 'source'])) return false
    const entry = file as Record<string, unknown>
    if (!isBoundedProjectPath(entry.path) || typeof entry.source !== 'string' || !isWellFormedUnicode(entry.source))
      return false
    characters += entry.source.length
    if (characters > MAX_GEOMETRY_SOURCE_CHARACTERS * 16) return false
  }
  const libraryPaths = project.libraryPaths
  return (
    libraryPaths === undefined ||
    (Array.isArray(libraryPaths) &&
      libraryPaths.length <= MAX_PROJECT_LIBRARY_PATHS &&
      libraryPaths.every(isBoundedProjectPath))
  )
}

export function isGeometryWorkerRequest(value: unknown): value is GeometryWorkerRequest {
  try {
    if (!isRecord(value) || !hasBoundedDataProperties(value, 12)) return false
    const candidate = value as Partial<GeometryWorkerRequest>
    const envelopeIsValid =
      candidate.protocolVersion === GEOMETRY_WORKER_PROTOCOL_VERSION &&
      (candidate.type === 'build' || candidate.type === 'cancel' || candidate.type === 'sweep-preview-ack') &&
      isNonNegativeSafeInteger(candidate.documentRevision) &&
      isNonNegativeSafeInteger(candidate.jobId)
    if (!envelopeIsValid) return false
    if (candidate.type === 'build') {
      const build = candidate as Partial<GeometryBuildRequest>
      return (
        hasExactKeys(
          value,
          ['protocolVersion', 'type', 'documentRevision', 'jobId', 'source', 'sourceSha256', 'quality'],
          ['selectionSurfaces', 'acknowledgeSweepPreviews', 'project'],
        ) &&
        (build.project === undefined || isGeometryProjectSources(build.project)) &&
        (build.acknowledgeSweepPreviews === undefined || typeof build.acknowledgeSweepPreviews === 'boolean') &&
        (build.selectionSurfaces === undefined || typeof build.selectionSurfaces === 'boolean') &&
        typeof build.source === 'string' &&
        build.source.length <= MAX_GEOMETRY_SOURCE_CHARACTERS &&
        isWellFormedUnicode(build.source) &&
        typeof build.sourceSha256 === 'string' &&
        /^[a-f0-9]{64}$/.test(build.sourceSha256) &&
        sha256Hex(build.source) === build.sourceSha256 &&
        isQuality(build.quality)
      )
    }
    if (candidate.type === 'sweep-preview-ack')
      return (
        hasExactKeys(value, [
          'protocolVersion',
          'type',
          'documentRevision',
          'jobId',
          'quality',
          'sourceSha256',
          'nodeId',
          'sections',
        ]) &&
        isQuality(candidate.quality) &&
        typeof candidate.sourceSha256 === 'string' &&
        /^[a-f0-9]{64}$/.test(candidate.sourceSha256) &&
        typeof candidate.nodeId === 'string' &&
        candidate.nodeId.length > 0 &&
        candidate.nodeId.length <= GEOMETRY_WORKER_PAYLOAD_LIMITS.identityCharacters &&
        Number.isInteger(candidate.sections) &&
        (candidate.sections as number) >= 2 &&
        (candidate.sections as number) <= 1025
      )
    const cancel = candidate as Partial<GeometryCancelRequest>
    return (
      hasExactKeys(value, ['protocolVersion', 'type', 'documentRevision', 'jobId', 'reason']) &&
      isCancelReason(cancel.reason)
    )
  } catch {
    return false
  }
}

function isKernelJobProgress(value: unknown): boolean {
  if (!isRecord(value) || !hasExactKeys(value, ['kind', 'done', 'total', 'steps'])) return false
  const { kind, done, total, steps } = value
  return (
    (kind === 'mesh-boolean' || kind === 'render-prepare') &&
    Number.isSafeInteger(done) &&
    Number.isSafeInteger(total) &&
    Number.isSafeInteger(steps) &&
    (done as number) >= 0 &&
    (done as number) <= (total as number) &&
    (steps as number) >= 1
  )
}

export function isGeometryWorkerEvent(value: unknown): value is GeometryWorkerWireEvent {
  try {
    if (!isRecord(value) || !hasBoundedDataProperties(value, 24) || !hasValidEventEnvelope(value)) return false

    switch (value.status) {
      case 'accepted':
        return (
          hasExactKeys(value, [
            'protocolVersion',
            'documentRevision',
            'jobId',
            'quality',
            'sourceSha256',
            'status',
            'phase',
          ]) && value.phase === 'queued'
        )
      case 'started':
        return (
          hasExactKeys(value, [
            'protocolVersion',
            'documentRevision',
            'jobId',
            'quality',
            'sourceSha256',
            'status',
            'phase',
          ]) &&
          (value.phase === 'initializing' || value.phase === 'compiling')
        )
      case 'progress':
        return (
          hasExactKeys(
            value,
            ['protocolVersion', 'documentRevision', 'jobId', 'quality', 'sourceSha256', 'status', 'phase', 'progress'],
            ['kernelJob'],
          ) &&
          (value.kernelJob === undefined || isKernelJobProgress(value.kernelJob)) &&
          (value.progress === null ||
            (typeof value.progress === 'number' &&
              Number.isFinite(value.progress) &&
              value.progress >= 0 &&
              value.progress <= 1))
        )
      case 'sweep-preview':
        return (
          hasExactKeys(
            value,
            [
              'protocolVersion',
              'documentRevision',
              'jobId',
              'quality',
              'sourceSha256',
              'status',
              'phase',
              'nodeId',
              'sections',
              'accepted',
              'sampledControlDeviation',
              'budget',
              'meshes',
            ],
            [
              'phaseResolved',
              'continuousBound',
              'continuousErrorUpper',
              'knownProfileErrorUpper',
              'frameTransportCertified',
              'certifiedErrorUpper',
              'endpointContourErrorUpper',
              'profileRegularityCertified',
              'wallRegularityCertified',
            ],
          ) &&
          value.phase === 'compiling' &&
          typeof value.nodeId === 'string' &&
          value.nodeId.length > 0 &&
          value.nodeId.length <= GEOMETRY_WORKER_PAYLOAD_LIMITS.identityCharacters &&
          Number.isInteger(value.sections) &&
          (value.sections as number) >= 2 &&
          (value.sections as number) <= 1025 &&
          typeof value.accepted === 'boolean' &&
          isNonNegativeFiniteNumber(value.sampledControlDeviation) &&
          isNonNegativeFiniteNumber(value.budget) &&
          hasSafeSuccessPayload({ ...value, warnings: [] }) &&
          (value.continuousBound === undefined || typeof value.continuousBound === 'boolean') &&
          (value.continuousBound !== true || isNonNegativeFiniteNumber(value.continuousErrorUpper)) &&
          (value.phaseResolved === undefined || typeof value.phaseResolved === 'boolean') &&
          (value.frameTransportCertified === undefined || typeof value.frameTransportCertified === 'boolean') &&
          (value.profileRegularityCertified === undefined || typeof value.profileRegularityCertified === 'boolean') &&
          (value.wallRegularityCertified === undefined ||
            value.wallRegularityCertified === null ||
            typeof value.wallRegularityCertified === 'boolean') &&
          (value.certifiedErrorUpper === undefined ||
            value.certifiedErrorUpper === null ||
            isNonNegativeFiniteNumber(value.certifiedErrorUpper)) &&
          (value.endpointContourErrorUpper === undefined ||
            value.endpointContourErrorUpper === null ||
            (Array.isArray(value.endpointContourErrorUpper) &&
              value.endpointContourErrorUpper.length === 2 &&
              value.endpointContourErrorUpper.every(isNonNegativeFiniteNumber))) &&
          (value.continuousErrorUpper === undefined || isNonNegativeFiniteNumber(value.continuousErrorUpper)) &&
          (value.knownProfileErrorUpper === undefined || isNonNegativeFiniteNumber(value.knownProfileErrorUpper)) &&
          (value.knownProfileErrorUpper === undefined ||
            value.continuousErrorUpper === undefined ||
            value.knownProfileErrorUpper === value.continuousErrorUpper) &&
          (value.continuousBound === undefined
            ? value.accepted ===
              ((value.knownProfileErrorUpper === undefined ||
                (value.knownProfileErrorUpper as number) <= (value.budget as number)) &&
                (value.sampledControlDeviation as number) <= (value.budget as number) &&
                (value.phaseResolved ?? true) &&
                (value.frameTransportCertified ?? true) &&
                (value.profileRegularityCertified ?? true) &&
                (value.wallRegularityCertified === undefined || value.wallRegularityCertified === true) &&
                (value.certifiedErrorUpper === undefined
                  ? value.continuousErrorUpper === undefined ||
                    (value.continuousErrorUpper as number) <= (value.budget as number)
                  : value.certifiedErrorUpper !== null &&
                    (value.certifiedErrorUpper as number) <= (value.budget as number)))
            : !value.accepted ||
              (value.continuousBound &&
                (value.knownProfileErrorUpper === undefined ||
                  (value.knownProfileErrorUpper as number) <= (value.budget as number)) &&
                (value.sampledControlDeviation as number) <= (value.budget as number) &&
                (value.phaseResolved ?? true) &&
                (value.frameTransportCertified ?? true) &&
                (value.profileRegularityCertified ?? true) &&
                (value.wallRegularityCertified === undefined || value.wallRegularityCertified === true) &&
                (value.certifiedErrorUpper === undefined
                  ? value.continuousErrorUpper === undefined ||
                    (value.continuousErrorUpper as number) <= (value.budget as number)
                  : value.certifiedErrorUpper !== null &&
                    (value.certifiedErrorUpper as number) <= (value.budget as number)))) &&
          (value.meshes as unknown[]).every(
            mesh =>
              isMeshData(mesh) &&
              !('nativeGeometry' in mesh) &&
              mesh.faceIdsAuthoritative === false &&
              mesh.provenance.every(run => run.source === null),
          )
        )
      case 'succeeded': {
        if (
          !hasExactKeys(
            value,
            [
              'protocolVersion',
              'documentRevision',
              'jobId',
              'quality',
              'sourceSha256',
              'status',
              'phase',
              'execution',
              'scene',
              'warnings',
              'volume',
              'surfaceArea',
              'reduced',
              'timings',
              'durationMs',
            ],
            ['measurements', 'operations', 'warningCodes'],
          )
        )
          return false
        // The eager view shares asset views between instances; deep checks run on it.
        const scene = materializeWireScene(value.scene)
        return (
          scene !== null &&
          value.phase === 'complete' &&
          isQuality(value.quality) &&
          isExecutionDescriptor(value.execution, value.quality) &&
          hasSafeSuccessPayload({ ...value, meshes: scene.meshes }, scene.assetBuffers) &&
          scene.meshes.every(isMeshData) &&
          isNonNegativeFiniteNumber(value.volume) &&
          isNonNegativeFiniteNumber(value.surfaceArea) &&
          typeof value.reduced === 'boolean' &&
          isPhaseTimings(value.timings) &&
          isNonNegativeFiniteNumber(value.durationMs)
        )
      }
      case 'failed':
        return (
          hasExactKeys(
            value,
            [
              'protocolVersion',
              'documentRevision',
              'jobId',
              'quality',
              'sourceSha256',
              'status',
              'phase',
              'error',
              'durationMs',
            ],
            ['execution'],
          ) &&
          optionalKey(
            value,
            'execution',
            candidate =>
              isQuality(value.quality) && isExecutionDescriptor(candidate, value.quality, 'runtime-or-planned'),
          ) &&
          isBuildError(value.error) &&
          isNonNegativeFiniteNumber(value.durationMs)
        )
      case 'cancelled':
        return (
          hasExactKeys(
            value,
            [
              'protocolVersion',
              'documentRevision',
              'jobId',
              'quality',
              'sourceSha256',
              'status',
              'phase',
              'reason',
              'durationMs',
            ],
            ['execution'],
          ) &&
          optionalKey(
            value,
            'execution',
            candidate =>
              isQuality(value.quality) && isExecutionDescriptor(candidate, value.quality, 'runtime-or-planned'),
          ) &&
          isCancelReason(value.reason) &&
          isNonNegativeFiniteNumber(value.durationMs)
        )
      case 'stale':
        return (
          hasExactKeys(
            value,
            [
              'protocolVersion',
              'documentRevision',
              'jobId',
              'quality',
              'sourceSha256',
              'status',
              'phase',
              'durationMs',
            ],
            ['execution', 'supersededBy'],
          ) &&
          optionalKey(
            value,
            'execution',
            candidate =>
              isQuality(value.quality) && isExecutionDescriptor(candidate, value.quality, 'runtime-or-planned'),
          ) &&
          optionalKey(
            value,
            'supersededBy',
            candidate =>
              isRecord(candidate) &&
              hasExactKeys(candidate, ['documentRevision', 'jobId']) &&
              isNonNegativeSafeInteger(candidate.documentRevision) &&
              isNonNegativeSafeInteger(candidate.jobId),
          ) &&
          isNonNegativeFiniteNumber(value.durationMs)
        )
      default:
        return false
    }
  } catch {
    return false
  }
}
