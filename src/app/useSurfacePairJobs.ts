import type { Ref } from 'svet'
import { createSolidPreviewWorker } from '../kernel/solidPreviewWorker'
import type { MainSolidWorkerClient } from '../kernel/mainSolidWorkerClient'
import type { SurfaceBlendOptions } from '../kernel/surfaceBlend'
import type { SurfaceDeviationOptions } from '../kernel/surfaceDeviation'
import { useBoundNativeInspection } from './useBoundNativeInspection'

type Worker = Pick<MainSolidWorkerClient, 'run' | 'cancel' | 'dispose'>
const identity = (o: unknown) => ({ requestIdentity: JSON.stringify(o) })

export function useSurfaceDeviation(
  options: Ref<SurfaceDeviationOptions | undefined>,
  active: Ref<boolean>,
  worker: Worker = createSolidPreviewWorker(),
) {
  return useBoundNativeInspection(
    options,
    active,
    identity,
    o => worker.run({ kind: 'surfaceDeviation', options: o }),
    worker,
  )
}

export function useSurfaceBlend(
  options: Ref<SurfaceBlendOptions | undefined>,
  active: Ref<boolean>,
  worker: Worker = createSolidPreviewWorker(),
) {
  return useBoundNativeInspection(
    options,
    active,
    identity,
    o => worker.run({ kind: 'surfaceBlend', options: o }),
    worker,
  )
}
