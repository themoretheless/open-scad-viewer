import { MainSolidWorkerClient } from './mainSolidWorkerClient'
import { getCompiledBrowserGeometryModule } from './geometry/kernel'
import artifactIdentity from '../generated/geometry-kernels/identity'
/** Preview cancellation must not interrupt inspection or other modeling clients. */
export function createSolidPreviewWorker(reuseCompiledKernel = false) {
  return new MainSolidWorkerClient(() => {
    const worker = new Worker(new URL('../workers/mainSolid.worker.ts', import.meta.url), { type: 'module' })
    const module = reuseCompiledKernel ? getCompiledBrowserGeometryModule() : undefined
    if (module) {
      try {
        worker.postMessage({ kind: 'solidKernelBootstrap', module, identity: artifactIdentity })
      } catch {
        // A browser that cannot clone the compiled module loads the verified artifact in the worker.
      }
    }
    return worker
  })
}
