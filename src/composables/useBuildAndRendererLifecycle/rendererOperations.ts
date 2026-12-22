import type { WebGPURenderer } from '../../render/webgpuRenderer'
import { createViewportRenderer } from '../../render/viewportRendererFactory'
import { subscribeDisplayBudget } from '../../render/displayBudgetSetting'
import { getAntiAliasingMode, subscribeAntiAliasingMode } from '../../render/antiAliasing'
import type { RendererOperationsContext } from './rendererOperationsContext'
import { applyRendererAppearance } from './rendererAppearance'
import { createGeometryPublisher } from './geometryPublication'
import { createRendererRecovery } from './rendererRecovery'
export function createRendererOperations(context: RendererOperationsContext) {
  // One subscription per lifecycle; it always targets the current renderer.
  let unsubscribeDisplayBudget: (() => void) | null = null
  let unsubscribeAntiAliasing: (() => void) | null = null
  const recoverRenderer = createRendererRecovery(context)
  const handleGeometryResponse = createGeometryPublisher(context)
  async function initializeViewportRenderer() {
    const canvas = context.options.canvasRef.value
    if (
      !canvas ||
      !context.options.isComponentActive() ||
      !context.options.sourceViewportVisible.value ||
      context.options.rendererInitializing.value
    )
      return
    context.options.rendererInitializing.value = true
    context.options.rendererUnavailableMessage.value = ''
    // Only the recording test seam resolves asynchronously; the WebGPU path stays synchronous.
    const created = createViewportRenderer()
    const nextRenderer = created instanceof Promise ? await created : created
    const ok = await nextRenderer.init(canvas)
    if (!context.options.isComponentActive() || !context.options.sourceViewportVisible.value) {
      nextRenderer.destroy()
      context.options.rendererInitializing.value = false
      return
    }
    if (!ok) {
      const status = nextRenderer.currentStatus
      context.options.rendererUnavailableMessage.value =
        status.status === 'unavailable'
          ? status.message
          : status.status === 'error'
            ? status.error.message
            : context.options.translate('noGpu')
      nextRenderer.destroy()
      context.renderer = null
      context.options.gpuOk.value = false
      context.options.rendererInitializing.value = false
      return
    }

    context.renderer?.destroy()
    context.renderer = nextRenderer
    bindRendererCallbacks(nextRenderer)
    applyRendererAppearance(context, nextRenderer)
    nextRenderer.setAntiAliasingMode(getAntiAliasingMode())
    unsubscribeDisplayBudget ??= subscribeDisplayBudget(budget => context.renderer?.setDisplayBudget(budget))
    unsubscribeAntiAliasing ??= subscribeAntiAliasingMode(mode => context.renderer?.setAntiAliasingMode(mode))
    if (context.options.sceneMeshes.value.length) {
      nextRenderer.setMeshes(context.options.sceneMeshes.value)
      nextRenderer.setMeshVisibilityBatch(context.options.meshVisibility.value)
      if (context.options.selectedMesh.value !== null) nextRenderer.selectMesh(context.options.selectedMesh.value)
      context.options.applySection()
      context.options.syncSourceHighlightFromEditor()
      nextRenderer.fitView()
    }
    context.options.gpuOk.value = true
    context.options.rendererInitializing.value = false
  }
  function bindRendererCallbacks(instance: WebGPURenderer) {
    instance.onSelectionChange = (index, isIsolated, hit) => {
      if (context.options.viewportController.isRecovering || context.mainPreviewActive) return
      if (context.options.mainShiftSelection.value && index !== null) {
        const ids = new Set(context.options.mainSelectedIndices.value)
        if (ids.has(index)) ids.delete(index)
        else ids.add(index)
        context.options.mainSelectedIndices.value = [...ids]
        if (!ids.has(index)) {
          index = context.options.mainSelectedIndices.value.at(-1) ?? null
          hit = null
        }
      } else if (!context.mainPreserveGroup) {
        context.options.mainSelectedIndices.value = index === null ? [] : [index]
      }
      context.options.mainShiftSelection.value = false
      context.options.sceneController.applyRendererSelection(index, isIsolated, hit)
    }
    instance.onHoverChange = hit => {
      if (context.options.viewportController.isRecovering || context.mainPreviewActive) return
      context.options.sceneController.applyRendererHover(hit)
    }
    instance.onMeasurementChange = (value, active) => {
      if (context.options.viewportController.isRecovering || context.mainPreviewActive) return
      context.options.sceneController.applyRendererMeasurement(value, active)
    }
    instance.onCameraHistoryChange = available => {
      context.options.viewportController.applyHistoryAvailability(available)
    }
    instance.onFrameSubmitted = (token, at) => {
      if (instance !== context.renderer) return
      if (!context.pendingPerformanceFrame || context.pendingPerformanceFrame.frameToken !== token) return
      if (context.performanceHistory.submitted(context.pendingPerformanceFrame.historyToken, at)) {
        context.performanceSamples.value = context.performanceHistory.snapshot()
      }
    }
    instance.onCameraChange = context.options.syncCameraState
    instance.onStatusChange = event => context.handleRendererStatus(instance, event)
    context.options.viewportController.applyHistoryAvailability(instance.canGoToPreviousView)
    context.options.syncCameraState(instance.getCameraState())
  }
  return { initializeViewportRenderer, bindRendererCallbacks, recoverRenderer, handleGeometryResponse }
}
