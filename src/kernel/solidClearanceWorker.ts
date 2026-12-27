import { reportCadProgress } from '../app/cadProgress'
import { createPooledSolidWorkerClient } from './solidWorkerPool'
/** Independent worker ownership prevents inspection from cancelling modeling jobs. */
export function createSolidClearanceWorker() {
  return createPooledSolidWorkerClient(reportCadProgress())
}
