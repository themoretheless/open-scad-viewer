import { expect } from 'vitest'
import { createMainSolidWorkerHandler } from '../../src/kernel/mainSolidWorkerRuntime'
import {
  type MainSolidJob,
  type MainSolidResponse,
  type MainSolidResults,
  mainSolidExpectation,
  mainSolidResult,
} from '../../src/kernel/mainSolidProtocol'

export async function runCadWorker<K extends MainSolidJob['kind']>(
  job: Extract<MainSolidJob, { kind: K }>,
): Promise<MainSolidResults[K]> {
  const replies: MainSolidResponse[] = []
  const run = createMainSolidWorkerHandler(message => replies.push(message))
  const expected = mainSolidExpectation(job)
  await run({ version: 1, id: 1, job })
  expect(replies).toHaveLength(1)
  const r = replies[0]!
  if (!r.ok) throw Error(JSON.stringify(r.error))
  expect(r.kind).toBe(job.kind)
  expect(mainSolidResult(expected, r.result)).toBe(true)
  return r.result as MainSolidResults[K]
}
