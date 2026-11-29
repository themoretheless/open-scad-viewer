import {
  GEOMETRY_WORKER_PROTOCOL_VERSION,
  type GeometryBuildRequest,
  type GeometryWorkerWireEvent,
} from '../kernel/geometryWorkerProtocol'

export function postEvent(event: GeometryWorkerWireEvent, transfer: Transferable[] = []) {
  self.postMessage(event, { transfer })
}

type DistributiveOmit<T, K extends PropertyKey> = T extends unknown ? Omit<T, Extract<keyof T, K>> : never
type GeometryJobEventPayload = DistributiveOmit<
  GeometryWorkerWireEvent,
  'protocolVersion' | 'documentRevision' | 'jobId' | 'quality' | 'sourceSha256'
>

export function jobEvent<T extends GeometryJobEventPayload>(
  request: GeometryBuildRequest,
  event: T,
): GeometryWorkerWireEvent {
  return {
    protocolVersion: GEOMETRY_WORKER_PROTOCOL_VERSION,
    documentRevision: request.documentRevision,
    jobId: request.jobId,
    quality: request.quality,
    sourceSha256: request.sourceSha256,
    ...event,
  } as GeometryWorkerWireEvent
}
