import type { WebGPURenderer } from '../../render/webgpuRenderer'
import type { RendererRecoveryNavigationSnapshot } from '../useBuildAndRendererLifecycle'
import type { RendererOperationsContext } from './rendererOperationsContext'
import { applyRendererAppearance } from './rendererAppearance'
/** Rebuild the scene and navigation of a renderer whose GPU device was lost. */
export function createRendererRecovery(context: RendererOperationsContext) {
  async function recoverRenderer(
    instance: WebGPURenderer,
    navigation: RendererRecoveryNavigationSnapshot = {
      camera: instance.getCameraState(),
      history: instance.getCameraHistorySnapshot(),
    },
  ) {
    const canvas = context.options.canvasRef.value
    if (!canvas || context.renderer !== instance) {
      context.rendererRecoveryGate.reset()
      return
    }
    const token = context.options.viewportController.beginRecovery()
    // Triangle identities and hover ownership are renderer-local. Object
    // selection can be restored by scene identity, but stale surface hits cannot.
    context.options.selectedHit.value = null
    context.options.sceneController.applyRendererHover(null)
    let ready = false
    let failureMessage = context.options.translate('gpuRecoverFailed')

    try {
      const recovered = await instance.init(canvas)
      if (!context.options.viewportController.isCurrentRecovery(token) || context.renderer !== instance) return
      if (!recovered) return
      if (instance.currentStatus.status === 'device-lost' && !context.rendererRecoveryGate.mustDeferReady) {
        context.rendererRecoveryGate.registerDeviceLoss()
      }
      if (context.rendererRecoveryGate.mustDeferReady) return

      applyRendererAppearance(context, instance)
      // Builds can complete while adapter/device acquisition is pending. The CPU
      // scene and Vue state are authoritative, so re-read them after the await.
      const currentVisibility = [...context.options.meshVisibility.value]
      const selectionCandidate = context.options.selectedMesh.value
      const currentSelection =
        selectionCandidate !== null &&
        Number.isInteger(selectionCandidate) &&
        selectionCandidate >= 0 &&
        selectionCandidate < context.options.sceneMeshes.value.length &&
        currentVisibility[selectionCandidate] !== false
          ? selectionCandidate
          : null
      const currentIsolation = currentSelection !== null && context.options.isolated.value
      const currentMeasurement = context.options.measurement.value
      const currentMeasureActive = context.options.measureActive.value
      context.options.selectedMesh.value = currentSelection
      context.options.isolated.value = currentIsolation
      if (context.options.sceneMeshes.value.length) {
        instance.setMeshes(context.options.sceneMeshes.value)
        instance.setMeshVisibilityBatch(currentVisibility)
        if (currentSelection !== null) {
          instance.selectMesh(currentSelection)
          if (currentIsolation) instance.toggleIsolateSelection()
        }
      }
      instance.restoreCameraState(navigation.camera)
      if (!instance.restoreCameraHistory(navigation.history))
        throw new Error(context.options.translate('gpuRecoverFailed'))
      instance.restoreMeasurement(currentMeasurement, currentMeasureActive)
      context.options.applySection()
      context.options.syncSourceHighlightFromEditor()
      if (instance.currentStatus.status === 'device-lost' && !context.rendererRecoveryGate.mustDeferReady) {
        context.rendererRecoveryGate.registerDeviceLoss()
      }
      if (!context.rendererRecoveryGate.mustDeferReady) ready = true
    } catch (caught) {
      failureMessage = caught instanceof Error ? caught.message : context.options.translate('gpuRecoverFailed')
    } finally {
      context.options.viewportController.completeRecovery(token)
      // eslint-disable-next-line no-unsafe-finally -- catch already absorbed the failure; finally only decides the recovery outcome
      if (!context.options.viewportController.isCurrentRecovery(token) || context.renderer !== instance) return

      const completion = context.rendererRecoveryGate.completeAttempt()
      if (completion === 'retry') {
        void recoverRenderer(instance, navigation)
        // eslint-disable-next-line no-unsafe-finally -- catch already absorbed the failure; finally only decides the recovery outcome
        return
      }

      if (!ready || completion === 'exhausted' || instance.currentStatus.status === 'device-lost') {
        context.options.gpuOk.value = false
        context.options.error.value = failureMessage
        // eslint-disable-next-line no-unsafe-finally -- catch already absorbed the failure; finally only decides the recovery outcome
        return
      }

      context.options.selectedHit.value = null
      context.options.sceneController.applyRendererHover(null)
      context.options.gpuOk.value = true
      if (context.options.error.value === context.options.translate('gpuRecoverFailed'))
        context.options.error.value = ''
      context.options.showNotice(context.options.translate('gpuRecovered'))
    }
  }
  return recoverRenderer
}
