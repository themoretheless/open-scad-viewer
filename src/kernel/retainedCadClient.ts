import type { SurfaceInspection } from './surfaceInspection'
import type { NurbsSurface } from './nurbsSurface'
import type { ExactFullRoundHistoryDocument } from './exactFullRoundHistory'
import type { GraphRequest, StepExportRequest, RetainedCadJob } from './retainedCad'
import type { MainSolidResults } from './mainSolidProtocol'
import type { MainSolidRunOptions } from './mainSolidWorkerClient'
import type { DirectDocument } from '../app/directModeling'

type RunOptions = Pick<MainSolidRunOptions, 'signal' | 'documentDelta'>
export interface StepImportOptions extends RunOptions {
  /** `false` leaves the original that the project keeps as it is. */
  keepOriginal?: boolean
}

/** Aborting a browser request terminates its WASM worker. */
async function runOwned<K extends RetainedCadJob['kind']>(
  job: Extract<RetainedCadJob, { kind: K }>,
  options: RunOptions,
): Promise<MainSolidResults[K]> {
  const { signal } = options
  if (typeof Worker === 'undefined') {
    const [{ warmGeometryKernel }, { executeRetainedCad }] = await Promise.all([
      import('./geometry/kernel'),
      import('./retainedCad'),
    ])
    await warmGeometryKernel()
    signal?.throwIfAborted()
    const result = await executeRetainedCad(job)
    signal?.throwIfAborted()
    return result as MainSolidResults[K]
  }
  const { createSolidPreviewWorker } = await import('./solidPreviewWorker')
  signal?.throwIfAborted()
  const client = createSolidPreviewWorker()
  try {
    return await client.run<K>(job, options)
  } finally {
    client.dispose()
  }
}

/** Take ownership before the first await. */
async function run<K extends RetainedCadJob['kind']>(job: Extract<RetainedCadJob, { kind: K }>, signal?: AbortSignal) {
  signal?.throwIfAborted()
  return runOwned<K>(structuredClone(job), { signal })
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

/** `document` is not copied, and so must not be changed meanwhile, which published documents never are. */
export const importStepInWorker = (
  text: string,
  document: DirectDocument,
  { keepOriginal, ...options }: StepImportOptions = {},
) =>
  runOwned<'stepImport'>(
    { kind: 'stepImport', text, document, ...(keepOriginal !== undefined && { keepOriginal }) },
    options,
  )
