import { reportCadProgress } from '../app/cadProgress'
import { createPooledSolidWorkerClient, releaseIdleSolidWorkers } from './solidWorkerPool'
export { releaseIdleSolidWorkers }
/** Preview cancellation must not interrupt inspection or other modeling clients. */
export function createSolidPreviewWorker() {
  return createPooledSolidWorkerClient(reportCadProgress())
}
