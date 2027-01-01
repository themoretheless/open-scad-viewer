import type { PhotoComparison, PhotoScaleEstimate } from '../app/photogrammetry/measure'
import { compilePhotogrammetryKernel } from '../app/photogrammetry/module'
import type { PhotoMeasureRequest, PhotoWorkerEvent, PhotoWorkerRequest } from '../app/photogrammetry/workerProtocol'

/** One disposable Worker for one request; ending it is the only way to stop a step. */
export function startPhotoWorker(
  request: PhotoWorkerRequest | PhotoMeasureRequest,
  transfer: Transferable[],
  onEvent: (event: PhotoWorkerEvent) => void,
  onCrash: () => void,
): Worker {
  const worker = new Worker(new URL('../workers/photogrammetry.worker.ts', import.meta.url), { type: 'module' })
  worker.onerror = onCrash
  worker.onmessage = (event: MessageEvent<PhotoWorkerEvent>) => onEvent(event.data)
  worker.postMessage(request, transfer)
  return worker
}

type WithoutModule<T> = T extends unknown ? Omit<T, 'module'> : never
interface Answers {
  compare: PhotoComparison
  scale: PhotoScaleEstimate
}

/** A measurement without photos. After `stop` nothing is reported. */
export function measurePhoto<R extends WithoutModule<PhotoMeasureRequest>>(
  request: R,
  done: (result: Answers[R['measure']]) => void,
  failed: (message: string | null) => void,
): { stop(): void } {
  let worker: Worker | null = null
  let active = true
  const end = (report: () => void) => {
    if (!active) return
    stop()
    report()
  }
  const stop = () => {
    active = false
    worker?.terminate()
    worker = null
  }
  compilePhotogrammetryKernel().then(
    module => {
      if (!active) return
      worker = startPhotoWorker(
        { module, ...request } as PhotoMeasureRequest,
        [],
        event => {
          if (event.type === 'comparison' || event.type === 'scale') {
            end(() => done(event.result as Answers[R['measure']]))
          }
          if (event.type === 'error') end(() => failed(event.message))
        },
        () => end(() => failed(null)),
      )
    },
    error => end(() => failed(error instanceof Error ? error.message : String(error))),
  )
  return { stop }
}
