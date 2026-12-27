import type { MainSolidProgress } from './mainSolidProtocol'
import { MainSolidWorkerClient, type MainSolidPort } from './mainSolidWorkerClient'

const MAX_IDLE_WORKERS = 3
const IDLE_EVICTION_MS = 15_000

const idlePool: MainSolidPort[] = []
let idleEvictionTimer: ReturnType<typeof setTimeout> | null = null

function scheduleIdleSweep() {
  if (idleEvictionTimer !== null || idlePool.length === 0 || typeof setTimeout !== 'function') return
  idleEvictionTimer = setTimeout(() => {
    idleEvictionTimer = null
    // Retain at most 1 warm worker during extended pauses; terminate extras.
    while (idlePool.length > 1) {
      idlePool.shift()?.terminate()
    }
  }, IDLE_EVICTION_MS)
  ;(idleEvictionTimer as { unref?: () => void }).unref?.()
}

function acquireMainSolidPort(): MainSolidPort {
  const warm = idlePool.pop()
  if (warm) return warm
  return new Worker(new URL('../workers/mainSolid.worker.ts', import.meta.url), { type: 'module' })
}

function releaseMainSolidPort(port: MainSolidPort): void {
  if (idlePool.length >= MAX_IDLE_WORKERS) {
    port.terminate()
    return
  }
  idlePool.push(port)
  scheduleIdleSweep()
}

/** Terminates all pooled idle CAD workers (e.g. when the Solid workspace closes). */
export function releaseIdleSolidWorkers(): void {
  if (idleEvictionTimer !== null) {
    clearTimeout(idleEvictionTimer)
    idleEvictionTimer = null
  }
  while (idlePool.length > 0) {
    idlePool.pop()?.terminate()
  }
}

export function createPooledSolidWorkerClient(
  onProgress?: (progress: MainSolidProgress | null) => void,
): MainSolidWorkerClient {
  return new MainSolidWorkerClient(acquireMainSolidPort, { release: releaseMainSolidPort, onProgress })
}
