import type { SurfaceInspection } from './surfaceInspection'
import type { NurbsSurface } from './nurbsSurface'
import type { ExactFullRoundHistoryDocument } from './exactFullRoundHistory'
import type { GraphRequest, StepExportRequest, RetainedCadJob } from './retainedCad'
import type { MainSolidResults } from './mainSolidProtocol'

/** Take ownership before the first await. Aborting a browser request terminates its WASM worker. */
async function run<K extends RetainedCadJob['kind']>(
  job: Extract<RetainedCadJob, { kind: K }>,
  signal?: AbortSignal,
): Promise<MainSolidResults[K]> {
  signal?.throwIfAborted()
  const snapshot = structuredClone(job)
  if (typeof Worker === 'undefined') {
    const [{ warmGeometryKernel }, { executeRetainedCad }] = await Promise.all([
      import('./geometry/kernel'),
      import('./retainedCad'),
    ])
    await warmGeometryKernel()
    signal?.throwIfAborted()
    const result = await executeRetainedCad(snapshot)
    signal?.throwIfAborted()
    return result as MainSolidResults[K]
  }
  const { createPooledSolidWorkerClient } = await import('./solidWorkerPool')
  signal?.throwIfAborted()
  const client = createPooledSolidWorkerClient()
  try {
    return await client.run<K>(snapshot, { signal })
  } finally {
    client.dispose()
  }
}

export const directEditInWorker = (request: import('./directEditPreview').DirectEditRequest, signal?: AbortSignal) =>
  run<'directHistory'>({ kind: 'directHistory', request }, signal)

export const retainedFeatureInWorker = (
  request: import('./retainedFeature').RetainedFeatureRequest,
  signal?: AbortSignal,
) => run<'retainedFeature'>({ kind: 'retainedFeature', request }, signal)

export const stepPmiInWorker = (request: import('./cadStepPmi').StepPmiRequest, signal?: AbortSignal) =>
  run<'stepPmi'>({ kind: 'stepPmi', request }, signal)

export const surfaceBodyPreview = (request: import('./surfaceBodyPreview').SurfaceBodyRequest, signal?: AbortSignal) =>
  run<'surfaceBody'>({ kind: 'surfaceBody', request }, signal)

export const graphSnapshot = (request: GraphRequest, signal?: AbortSignal) =>
  run<'graphSnapshot'>({ kind: 'graphSnapshot', request }, signal)
export const fullRoundExchange = (history: ExactFullRoundHistoryDocument, signal?: AbortSignal) =>
  run<'fullRoundExchange'>({ kind: 'fullRoundExchange', history }, signal)
export const stepExport = async (request: StepExportRequest, signal?: AbortSignal) =>
  (await run<'stepExport'>({ kind: 'stepExport', request }, signal)).text

export const surfaceAudit = (surface: NurbsSurface, query: SurfaceInspection, signal?: AbortSignal) =>
  run<'surfaceAudit'>({ kind: 'surfaceAudit', surface, query }, signal)

export const importStepSplinesInWorker = (text: string, family: 'curves' | 'surfaces', signal?: AbortSignal) =>
  run<'stepImportSplines'>({ kind: 'stepImportSplines', text, family }, signal)
