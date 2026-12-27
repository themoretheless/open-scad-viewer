import type { DirectDocument } from '../app/directModeling'
import { directDocumentDelta, isDirectDocumentDelta } from './directDocumentDelta'
import type { MainSolidJob } from './mainSolidProtocol'

/** The document a job works on: its `document` field, or the first of its arguments. */
export function jobDocument(job: MainSolidJob): DirectDocument | undefined {
  const found = 'document' in job ? job.document : 'args' in job ? job.args[0] : undefined
  return found && typeof found === 'object' && 'bodies' in found ? found : undefined
}

export function withJobDocument(job: MainSolidJob, document: DirectDocument | null): MainSolidJob {
  if ('args' in job) return { ...job, args: [document, ...job.args.slice(1)] } as MainSolidJob
  return { ...job, document } as MainSolidJob
}

/** The answer of a document job with its document replaced by the difference from the one it worked on. */
export function documentAnswer<T>(base: DirectDocument, result: T): T {
  if (!result || typeof result !== 'object') return result
  const delta = (next: unknown) =>
    next && typeof next === 'object' && 'bodies' in next && !isDirectDocumentDelta(next)
      ? directDocumentDelta(base, next as DirectDocument)
      : next
  return ('document' in result ? { ...result, document: delta(result.document) } : delta(result)) as T
}
