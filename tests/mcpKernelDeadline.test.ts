import { beforeAll, expect, it } from 'vitest'
import { createBrepTorus, tessellateNurbsBrep, type NurbsBrep } from '../src/kernel/geometry/brep'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { limitKernelRequests } from '../src/mcp/kernelDeadline'
import { GeometryDeadlineExceededError } from '../src/mcp/geometryService'
import { InvalidToolInputError } from '../src/mcp/publicError'
import { refusedInput } from '../src/mcp/publicError/refusedInput'

let part: NurbsBrep
beforeAll(async () => {
  await warmGeometryKernel()
  part = createBrepTorus(20, 5)
})

it('refuses kernel requests that take longer than the deadline of the server', () => {
  const release = limitKernelRequests(0)
  let refusal: unknown
  try {
    tessellateNurbsBrep(part, 24)
  } catch (error) {
    refusal = refusedInput(error, 'The model cannot be shown')
  } finally {
    release()
  }
  // Not an error of the input: the caller must not look for one there.
  expect(refusal).toBeInstanceOf(GeometryDeadlineExceededError)
  expect(refusedInput(Error('Two faces overlap'), 'The model cannot be shown')).toBeInstanceOf(InvalidToolInputError)
  expect(refusedInput('?', 'The model cannot be shown').message).toBe('The model cannot be shown')
})
