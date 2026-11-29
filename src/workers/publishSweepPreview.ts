import { sha256Hex } from '../core/sha256'
import { ownNurbsDisplayMesh } from '../language/rushFrontendScene'
import { tessellateNurbsPatches } from '../kernel/geometry/reconstruction'
import { meshTransferables } from '../core/mesh'
import { isGeometryWorkerEvent, type GeometryBuildRequest } from '../kernel/geometryWorkerProtocol'
import type { GeometryBuildControl } from '../kernel/geometryBuildEngine'
import { jobEvent, postEvent } from './geometryJobEvent'

export interface SweepPreviewJob {
  request: GeometryBuildRequest
  previewWait?: { nodeId: string; sections: number; release: () => void } | undefined
}

export async function publishSweepPreview(
  job: SweepPreviewJob,
  nodeId: string,
  preview: Parameters<NonNullable<GeometryBuildControl['onSweepPreview']>>[1],
) {
  const { request } = job
  const data = tessellateNurbsPatches({ patches: preview.patches, faceIds: preview.patches.map((_, i) => i) }, 4)
  const { mesh } = ownNurbsDisplayMesh(data, `entity:sweep-preview/${sha256Hex(nodeId)}`)
  mesh.faceIdsAuthoritative = false
  const event = jobEvent(request, {
    status: 'sweep-preview',
    phase: 'compiling',
    nodeId,
    sections: preview.report.sections,
    accepted: preview.report.accepted,
    ...(!('phaseResolved' in preview.report)
      ? {
          continuousBound: preview.report.continuousBound,
          ...(preview.report.continuousErrorUpper != null
            ? { continuousErrorUpper: preview.report.continuousErrorUpper }
            : {}),
          ...(preview.report.knownProfileErrorUpper != null
            ? { knownProfileErrorUpper: preview.report.knownProfileErrorUpper }
            : {}),
        }
      : {}),
    ...('phaseResolved' in preview.report
      ? {
          phaseResolved: preview.report.phaseResolved,
          frameTransportCertified: preview.report.frameTransportCertified,
          certifiedErrorUpper: preview.report.certifiedErrorUpper,
          endpointContourErrorUpper: preview.report.endpointContourErrorUpper,
          profileRegularityCertified: preview.report.profileRegularityCertified,
          wallRegularityCertified: preview.report.wallRegularityCertified,
          ...(preview.report.continuousErrorUpper != null
            ? { continuousErrorUpper: preview.report.continuousErrorUpper }
            : {}),
        }
      : {}),
    sampledControlDeviation: preview.report.sampledControlDeviation,
    budget: preview.report.budget,
    meshes: [mesh],
  })
  if (!isGeometryWorkerEvent(event)) throw new Error('Sweep preview exceeds worker payload contract')
  let acknowledged: Promise<void> | undefined
  if (request.acknowledgeSweepPreviews)
    acknowledged = new Promise<void>((resolve, reject) => {
      const timer = setTimeout(() => reject(new Error('Sweep preview acknowledgement timed out')), 5000)
      job.previewWait = {
        nodeId,
        sections: preview.report.sections,
        release: () => {
          clearTimeout(timer)
          resolve()
        },
      }
    })
  try {
    postEvent(event, meshTransferables([mesh]))
    if (acknowledged) await acknowledged
  } finally {
    job.previewWait?.release()
    job.previewWait = undefined
  }
}
