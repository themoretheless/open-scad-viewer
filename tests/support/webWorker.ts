import { Worker } from 'node:worker_threads'
import { isGeometryWorkerEvent, materializeGeometryWorkerEvent } from '../../src/kernel/geometryWorkerProtocol'

const harnessUrl = new URL('../fixtures/web-worker-node-harness.mjs', import.meta.url)

/** A browser worker of the app, running in a thread of Node. */
export function spawnWebWorker(entryUrl: URL, announceReady = true): Worker {
  return new Worker(harnessUrl, { workerData: { entryUrl: entryUrl.href, announceReady } })
}

export function waitForMessage<T>(
  worker: Worker,
  predicate: (value: unknown) => value is T,
  timeoutMs = 10_000,
): Promise<T> {
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      cleanup()
      reject(new Error('Timed out waiting for real Worker boundary message'))
    }, timeoutMs)
    const onMessage = (value: unknown) => {
      if (!predicate(value)) return
      cleanup()
      // Successes cross as a GeometryScene; assertions read the host mesh view.
      resolve((isGeometryWorkerEvent(value) ? materializeGeometryWorkerEvent(value) : value) as T)
    }
    const onError = (error: Error) => {
      cleanup()
      reject(error)
    }
    const cleanup = () => {
      clearTimeout(timeout)
      worker.off('message', onMessage)
      worker.off('error', onError)
    }
    worker.on('message', onMessage)
    worker.on('error', onError)
  })
}

export async function ready(worker: Worker, timeoutMs?: number): Promise<void> {
  await waitForMessage(
    worker,
    (value): value is { __webWorkerHarness: 'ready' } =>
      value !== null &&
      typeof value === 'object' &&
      (value as { __webWorkerHarness?: unknown }).__webWorkerHarness === 'ready',
    timeoutMs,
  )
}
