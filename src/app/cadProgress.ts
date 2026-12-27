import { computed, shallowRef } from 'svet'
import type { MainSolidProgress } from '../kernel/mainSolidProtocol'

/** How far the CAD requests that take long have come, by the client that waits for each. */
const running = shallowRef<ReadonlyMap<object, number>>(new Map())

/** Whole percents of the request with the longest way to go; null while nothing long runs. */
export const cadPercent = computed(() => (running.value.size ? Math.min(...running.value.values()) : null))

/** Stops what is shown, while the feature that started it can take it back. */
export const cadCancel = shallowRef<(() => void) | null>(null)

/** What one client tells of its requests: their progress, and `null` once a request has settled. */
export function reportCadProgress(): (progress: MainSolidProgress | null) => void {
  const client = {}
  return progress => {
    if (!progress && !running.value.has(client)) return
    const next = new Map(running.value)
    if (progress) next.set(client, Math.floor((100 * progress.completed) / progress.total))
    else next.delete(client)
    running.value = next
  }
}
