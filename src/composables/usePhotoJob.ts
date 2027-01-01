import { ref, shallowRef } from 'svet'
import { photoErrorText, type PhotoText } from '../app/photogrammetry/errors'
import type { PhotoWorkerEvent, PhotoWorkerRequest } from '../app/photogrammetry/workerProtocol'
import { startPhotoWorker } from './photoWorker'

/** One piece of work at a time. Work that was stopped or replaced is no longer active. */
export interface PhotoJob {
  signal: AbortSignal
  active(): boolean
}

const CRASH: PhotoText = ru =>
  ru ? 'Ошибка вычислительного процесса. Попробуйте меньше снимков.' : 'Compute worker failed. Try fewer photos.'

export function usePhotoJob() {
  const busy = ref(false)
  const stage = ref('')
  const message = shallowRef<PhotoText | null>(null)
  const warnings = shallowRef<readonly PhotoText[]>([])
  let worker: Worker | null = null
  let abort: AbortController | null = null
  let current: PhotoJob | null = null

  function finish() {
    busy.value = false
    stage.value = ''
    worker?.terminate()
    worker = null
    abort?.abort()
    abort = null
    current = null
  }
  function begin(first: string): PhotoJob {
    finish()
    clearNotes()
    busy.value = true
    stage.value = first
    const controller = new AbortController()
    abort = controller
    const job: PhotoJob = { signal: controller.signal, active: () => current === job }
    current = job
    return job
  }
  function clearNotes() {
    message.value = null
    warnings.value = []
  }
  function warn(text: PhotoText) {
    warnings.value = [...warnings.value, text]
  }
  /** Ends the job, unless it is over already. */
  function fail(job: PhotoJob, reason: PhotoText) {
    if (!job.active()) return
    message.value = reason
    finish()
  }
  const failWith = (job: PhotoJob, error: unknown) => fail(job, ru => photoErrorText(error, ru))

  function launch(job: PhotoJob, request: PhotoWorkerRequest, receive: (event: PhotoWorkerEvent) => void) {
    worker = startPhotoWorker(
      request,
      request.images.map(image => image.rgb.buffer),
      event => {
        if (!job.active()) return
        receive(event)
        if (event.type === 'error') failWith(job, event.message)
        if (event.type === 'done') finish()
      },
      () => fail(job, CRASH),
    )
  }
  return { busy, stage, message, warnings, begin, launch, warn, fail, failWith, finish, clearNotes }
}
export type PhotoJobState = ReturnType<typeof usePhotoJob>
