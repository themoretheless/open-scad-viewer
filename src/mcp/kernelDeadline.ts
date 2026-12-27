import { watchKernel } from '../kernel/geometry/kernelWatch'
import { GeometryDeadlineExceededError } from './geometryService'

const KERNEL_DEADLINE_MS = 120_000

/** Refuses the requests of this process to the exact kernel that take longer: the server answers nobody,
 * not even a cancellation, while the kernel works. Requests in workers have a deadline of their own. */
export function limitKernelRequests(deadlineMs = KERNEL_DEADLINE_MS): () => void {
  return watchKernel(
    (_stage, _percent, elapsedMs) => elapsedMs < deadlineMs,
    () => new GeometryDeadlineExceededError(deadlineMs),
  )
}
