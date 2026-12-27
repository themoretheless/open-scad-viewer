import { GeometryDeadlineExceededError } from '../geometryService'
import { InvalidToolInputError } from '../publicError'

/** What a tool answers when the kernel refuses its input. What the server has already put into words of its
 * own, and a passed deadline, which is not about the input, stay as they are. */
export function refusedInput(
  error: unknown,
  fallback: string,
  options?: ConstructorParameters<typeof InvalidToolInputError>[1],
): Error {
  if (error instanceof InvalidToolInputError || error instanceof GeometryDeadlineExceededError) return error
  return new InvalidToolInputError(error instanceof Error ? error.message : fallback, options)
}
