import { validOperationTree } from '../../core/operationTree'
import type { GeometryEvaluationResult } from '../../core/build'
import { MAX_NATIVE_GEOMETRY_CHARACTERS } from '../../core/nativeGeometry'
import {
  isNonNegativeFiniteNumber,
  isNonNegativeSafeInteger,
  isWellFormedUnicode,
} from '../../core/workerPayloadPrimitives'
import { GEOMETRY_WORKER_PAYLOAD_LIMITS } from './limits'
import {
  hasExactKeys,
  isDenseExactArray,
  isFloat32Payload,
  isMeshData,
  isPhaseTimings,
  isQuality,
  isRecord,
  isUint32Payload,
} from './isRecord'

function validMeasurements(rows: unknown): boolean {
  if (!isDenseExactArray(rows, 4096)) return false
  let characters = 0
  return rows.every(row => {
    if (!isRecord(row) || !hasExactKeys(row, ['node', 'operation', 'report'], ['step', 'iges'])) return false
    if (typeof row.node !== 'string' || !/^[A-Za-z][A-Za-z0-9_]{0,31}$/.test(row.node)) return false
    if (typeof row.operation !== 'string' || !/^[a-z][a-z0-9_]{0,95}$/.test(row.operation)) return false
    if (typeof row.report !== 'string') return false
    characters += row.report.length
    for (const key of ['step', 'iges']) {
      const attachment = row[key]
      if (attachment === undefined) continue
      if (typeof attachment !== 'string' || !isWellFormedUnicode(attachment)) return false
      characters += attachment.length
    }
    return characters <= MAX_NATIVE_GEOMETRY_CHARACTERS
  })
}

/**
 * Reject oversized publications before the deep element/BVH graph scan. This
 * loop is O(mesh count), never O(vertex/triangle count), and allocates no
 * scratch buffers.
 */
export function hasSafeSuccessPayload(
  value: Record<string, unknown>,
  sharedAssetBuffers: ReadonlySet<ArrayBuffer> = new Set(),
): boolean {
  if (
    !isDenseExactArray(value.meshes, GEOMETRY_WORKER_PAYLOAD_LIMITS.meshes) ||
    !isDenseExactArray(value.warnings, GEOMETRY_WORKER_PAYLOAD_LIMITS.warnings)
  )
    return false
  if (
    !value.warnings.every(
      warning => typeof warning === 'string' && warning.length <= GEOMETRY_WORKER_PAYLOAD_LIMITS.warningCharacters,
    )
  )
    return false

  if (value.warningCodes !== undefined) {
    const count = value.warnings.length
    if (!isDenseExactArray(value.warningCodes, count) || value.warningCodes.length !== count) return false
    if (
      !value.warningCodes.every(
        code => code === null || (typeof code === 'string' && /^[A-Z][A-Z0-9_]{0,63}$/.test(code)),
      )
    )
      return false
  }

  if (value.measurements !== undefined && !validMeasurements(value.measurements)) return false
  if (value.operations !== undefined && !validOperationTree(value.operations)) return false
  let nativeCharacters = 0
  let triangles = 0
  let bytes = 0
  let provenanceRuns = 0
  let textCharacters = (value.warnings as string[]).reduce((total, warning) => total + warning.length, 0)
  const entityIds = new Set<string>()
  const payloadBuffers = new Set<ArrayBuffer>()
  const countedAssetBuffers = new Set<ArrayBuffer>()
  for (const candidate of value.meshes) {
    if (
      !isRecord(candidate) ||
      !hasExactKeys(
        candidate,
        ['vertices', 'indices', 'bvh', 'edgeIndices', 'color', 'transform', 'faceIds', 'provenance', 'topology'],
        ['entityId', 'geometryAssetId', 'faceIdsAuthoritative', 'faceIdsInferred', 'nativeGeometry', 'lods'],
      ) ||
      !isFloat32Payload(candidate.vertices) ||
      !isUint32Payload(candidate.indices) ||
      !isUint32Payload(candidate.edgeIndices) ||
      (candidate.faceIdsInferred !== undefined && typeof candidate.faceIdsInferred !== 'boolean') ||
      (candidate.faceIdsAuthoritative !== undefined && typeof candidate.faceIdsAuthoritative !== 'boolean') ||
      !isUint32Payload(candidate.faceIds) ||
      !isFloat32Payload(candidate.transform) ||
      !isRecord(candidate.bvh) ||
      !hasExactKeys(candidate.bvh, [
        'version',
        'vertexStride',
        'leafSize',
        'nodeCount',
        'bounds',
        'nodes',
        'triangles',
      ]) ||
      !isFloat32Payload(candidate.bvh.bounds) ||
      !isUint32Payload(candidate.bvh.nodes) ||
      !isUint32Payload(candidate.bvh.triangles) ||
      candidate.indices.length % 3 !== 0 ||
      !isDenseExactArray(candidate.provenance, candidate.indices.length / 3)
    )
      return false
    if (candidate.nativeGeometry !== undefined) {
      if (
        !isRecord(candidate.nativeGeometry) ||
        !hasExactKeys(candidate.nativeGeometry, [
          'version',
          'nodeId',
          'kind',
          'revision',
          'geometryJson',
          'documentJson',
          'documentRevision',
        ])
      )
        return false
      const native = candidate.nativeGeometry
      if (typeof native.geometryJson !== 'string' || typeof native.documentJson !== 'string') return false
      nativeCharacters += native.geometryJson.length + native.documentJson.length
      if (nativeCharacters > MAX_NATIVE_GEOMETRY_CHARACTERS) return false
      bytes += 2 * (native.geometryJson.length + native.documentJson.length)
    }
    const views = [
      candidate.vertices,
      candidate.indices,
      candidate.edgeIndices,
      candidate.faceIds,
      candidate.transform,
      candidate.bvh.bounds,
      candidate.bvh.nodes,
      candidate.bvh.triangles,
    ] as const
    for (const [index, view] of views.entries()) {
      const buffer = view.buffer as ArrayBuffer
      // Scene assets back the vertices/indices of every instance; count their bytes once.
      if (index < 2 && sharedAssetBuffers.has(buffer)) {
        if (countedAssetBuffers.has(buffer)) bytes -= view.byteLength
        countedAssetBuffers.add(buffer)
        continue
      }
      if (payloadBuffers.has(buffer) || sharedAssetBuffers.has(buffer)) return false
      payloadBuffers.add(buffer)
    }
    if (candidate.lods !== undefined) {
      const lods = lodPayloadSize(candidate.lods, payloadBuffers)
      if (!lods) return false
      triangles += lods.triangles
      bytes += lods.bytes
    }
    if (candidate.entityId !== undefined) {
      if (typeof candidate.entityId !== 'string' || entityIds.has(candidate.entityId)) return false
      entityIds.add(candidate.entityId)
      textCharacters += candidate.entityId.length
    }
    if (candidate.geometryAssetId !== undefined) {
      if (typeof candidate.geometryAssetId !== 'string') return false
      textCharacters += candidate.geometryAssetId.length
    }
    for (const run of candidate.provenance) {
      if (
        !isRecord(run) ||
        !hasExactKeys(run, ['triangleStart', 'triangleEnd', 'source', 'backside']) ||
        (run.source !== null &&
          (!isRecord(run.source) ||
            !hasExactKeys(run.source, ['id', 'originalId', 'start', 'end', 'label'], ['operationId', 'instanceId'])))
      )
        return false
      if (isRecord(run.source)) {
        if (typeof run.source.label !== 'string') return false
        textCharacters += run.source.label.length
        if (run.source.operationId !== undefined) {
          if (typeof run.source.operationId !== 'string') return false
          textCharacters += run.source.operationId.length
        }
        if (run.source.instanceId !== undefined) {
          if (typeof run.source.instanceId !== 'string') return false
          textCharacters += run.source.instanceId.length
        }
      }
    }
    triangles += candidate.indices.length / 3
    provenanceRuns += candidate.provenance.length
    bytes +=
      candidate.vertices.byteLength +
      candidate.indices.byteLength +
      candidate.edgeIndices.byteLength +
      candidate.faceIds.byteLength +
      candidate.transform.byteLength +
      candidate.bvh.bounds.byteLength +
      candidate.bvh.nodes.byteLength +
      candidate.bvh.triangles.byteLength
    if (
      triangles > GEOMETRY_WORKER_PAYLOAD_LIMITS.triangles ||
      bytes > GEOMETRY_WORKER_PAYLOAD_LIMITS.bytes ||
      provenanceRuns > triangles + value.meshes.length ||
      textCharacters > GEOMETRY_WORKER_PAYLOAD_LIMITS.totalTextCharacters
    )
      return false
  }
  return true
}

/**
 * Two or three coarse-to-fine display levels: typed views owned by this
 * publication, a BVH, one provenance run and finite ordered error bounds.
 * Returns the levels' triangle and byte totals for the publication budget.
 */
function lodPayloadSize(value: unknown, payloadBuffers: Set<ArrayBuffer>): { triangles: number; bytes: number } | null {
  if (!isDenseExactArray(value, 3) || value.length < 2) return null
  let triangles = 0,
    bytes = 0,
    previous: { triangleCount: number; errorUpper: number } | null = null
  for (const level of value) {
    if (
      !isRecord(level) ||
      !hasExactKeys(level, [
        'vertices',
        'indices',
        'edgeIndices',
        'faceIds',
        'bvh',
        'provenance',
        'triangleCount',
        'errorUpper',
      ]) ||
      !isFloat32Payload(level.vertices) ||
      !isUint32Payload(level.indices) ||
      !isUint32Payload(level.edgeIndices) ||
      !isUint32Payload(level.faceIds) ||
      !isRecord(level.bvh) ||
      !hasExactKeys(level.bvh, ['version', 'vertexStride', 'leafSize', 'nodeCount', 'bounds', 'nodes', 'triangles']) ||
      !isFloat32Payload(level.bvh.bounds) ||
      !isUint32Payload(level.bvh.nodes) ||
      !isUint32Payload(level.bvh.triangles) ||
      !isNonNegativeSafeInteger(level.triangleCount) ||
      level.indices.length !== level.triangleCount * 3 ||
      level.faceIds.length !== level.triangleCount ||
      !isNonNegativeFiniteNumber(level.errorUpper) ||
      !isDenseExactArray(level.provenance, 1)
    )
      return null
    const run = level.provenance[0]
    if (
      !isRecord(run) ||
      !hasExactKeys(run, ['triangleStart', 'triangleEnd', 'source', 'backside']) ||
      run.triangleStart !== 0 ||
      run.triangleEnd !== level.triangleCount ||
      (run.source !== null &&
        (!isRecord(run.source) ||
          !hasExactKeys(run.source, ['id', 'originalId', 'start', 'end', 'label'], ['operationId', 'instanceId']) ||
          typeof run.source.label !== 'string' ||
          run.source.label.length > GEOMETRY_WORKER_PAYLOAD_LIMITS.warningCharacters))
    )
      return null
    if (previous && !(previous.triangleCount < level.triangleCount && previous.errorUpper > level.errorUpper))
      return null
    previous = { triangleCount: level.triangleCount, errorUpper: level.errorUpper }
    for (const view of [
      level.vertices,
      level.indices,
      level.edgeIndices,
      level.faceIds,
      level.bvh.bounds,
      level.bvh.nodes,
      level.bvh.triangles,
    ]) {
      const buffer = view.buffer as ArrayBuffer
      if (payloadBuffers.has(buffer)) return null
      payloadBuffers.add(buffer)
      bytes += view.byteLength
    }
    triangles += level.triangleCount
  }
  return { triangles, bytes }
}

/**
 * Validate a standalone kernel result before an MCP qualification supervisor
 * accepts data from a disposable child realm. This deliberately applies the
 * same bounded mesh checks as protocol-v5 success publication without adding a
 * Worker-v5 envelope or claiming that the qualification adapter is a v5
 * provider.
 */
export function isGeometryEvaluationResultPayload(value: unknown): value is GeometryEvaluationResult {
  if (
    !isRecord(value) ||
    !hasExactKeys(
      value,
      ['meshes', 'warnings', 'volume', 'surfaceArea', 'quality', 'reduced', 'timings'],
      ['measurements', 'operations', 'warningCodes'],
    ) ||
    !hasSafeSuccessPayload(value) ||
    !isDenseExactArray(value.meshes, GEOMETRY_WORKER_PAYLOAD_LIMITS.meshes) ||
    !value.meshes.every(isMeshData) ||
    !isDenseExactArray(value.warnings, GEOMETRY_WORKER_PAYLOAD_LIMITS.warnings) ||
    !value.warnings.every(
      warning => typeof warning === 'string' && warning.length <= GEOMETRY_WORKER_PAYLOAD_LIMITS.warningCharacters,
    ) ||
    !isQuality(value.quality) ||
    !isNonNegativeFiniteNumber(value.volume) ||
    !isNonNegativeFiniteNumber(value.surfaceArea) ||
    typeof value.reduced !== 'boolean' ||
    !isPhaseTimings(value.timings)
  )
    return false
  return true
}
