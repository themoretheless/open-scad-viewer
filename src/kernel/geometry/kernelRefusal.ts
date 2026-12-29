import { GeometryLeaseError, isGeometryKernelCancelled } from './kernelLeases'
import { kernelWatchRefusal } from './kernelWatch'

/** Lets another constructor try after a refusal of the geometry only: a stopped request, a cancelled kernel
 * or a crashed module ends the whole command. */
export function rethrowUnlessRefusal(error: unknown): void {
  const stopped = kernelWatchRefusal()
  if (stopped) throw stopped
  if (isGeometryKernelCancelled() || error instanceof GeometryLeaseError || error instanceof WebAssembly.RuntimeError)
    throw error
}
