import type { DirectDocument } from '../app/directModeling'
import { stepExport } from './retainedCadClient'

/** Export a detached copy of all components, without replacing any exact feature history. */
export function exportSolidStepAssembly(document: DirectDocument, signal?: AbortSignal): Promise<string> {
  return stepExport({ scope: 'assembly', document }, signal)
}
