import type { MainSolidProgress } from './mainSolidProtocol'
import type { KernelWatcher } from './geometry/kernelWatch'

/** A shorter operation says nothing, and a longer one no more often. */
const EVERY_MS = 100

/** Tells how far the kernel requests of one job have come, in whole percents that never go back. */
export function kernelProgress(post: (progress: MainSolidProgress) => void): KernelWatcher {
  let told = performance.now(),
    completed = 0
  return (phase, percent) => {
    const now = performance.now()
    if (percent > completed && now - told >= EVERY_MS) {
      told = now
      completed = percent
      post({ phase, completed, total: 100 })
    }
    return true
  }
}
