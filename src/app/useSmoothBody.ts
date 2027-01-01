import type { Ref } from 'svet'
import { createSolidPreviewWorker } from '../kernel/solidPreviewWorker'
import type { MainSolidWorkerClient } from '../kernel/mainSolidWorkerClient'
import type { SmoothBodyOptions } from '../kernel/smoothBody'
import { useBoundNativeInspection } from './useBoundNativeInspection'

export function useSmoothBody(
  options: Ref<SmoothBodyOptions | undefined>,
  active: Ref<boolean>,
  worker: Pick<MainSolidWorkerClient, 'run' | 'cancel' | 'dispose'> = createSolidPreviewWorker(),
) {
  return useBoundNativeInspection(
    options,
    active,
    // Another mesh replaces the options as a whole, so its size is enough here.
    o => ({ requestIdentity: [o.mesh.indices.length, o.sharpDegrees, o.maxDeviationMm].join(' ') }),
    o => worker.run({ kind: 'smoothBody', options: o }),
    worker,
  )
}
