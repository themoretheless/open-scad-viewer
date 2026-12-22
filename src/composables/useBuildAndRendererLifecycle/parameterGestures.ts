import { nextTick, type Ref } from 'svet'
import { AutoBuildScheduler } from '../../app/autoBuildScheduler'

export interface SweepViewportProgressSnapshot {
  sections: number
  deviation: number
  budget: number
  profileRegularityCertified?: boolean | undefined
  wallRegularityCertified?: boolean | null | undefined
  certifiedErrorUpper?: number | null | undefined
  continuousErrorUpper?: number | undefined
  phaseResolved?: boolean | undefined
  frameTransportCertified?: boolean | undefined
}

/** Hold automatic builds while a parameter slider is dragged and submit the final value once. */
export function createParameterGestures(
  autoBuildScheduler: AutoBuildScheduler,
  autoRender: Ref<boolean>,
  isComponentActive: () => boolean,
) {
  function beginParameterGesture(event: PointerEvent) {
    if (autoRender.value && event.target instanceof HTMLInputElement && event.target.type === 'range') {
      autoBuildScheduler.beginGesture()
    }
  }

  async function endParameterGesture() {
    // Vue source watchers must advance the revision before submitting the final value.
    await nextTick()
    if (isComponentActive() && autoRender.value) autoBuildScheduler.endGesture()
  }

  async function commitParameterControl(event: Event) {
    if (!(event.target instanceof HTMLInputElement) || event.target.type !== 'range') return
    await nextTick()
    if (isComponentActive() && autoRender.value) autoBuildScheduler.flush()
  }

  return { beginParameterGesture, endParameterGesture, commitParameterControl }
}
