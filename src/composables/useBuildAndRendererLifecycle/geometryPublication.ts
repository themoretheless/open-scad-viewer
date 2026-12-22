import { meshTransferables } from '../../core/mesh'
import { type PublishedGeometryBuild } from '../../app/buildCoordinator'
import { planGeometryPublication } from '../../app/buildPromotionPolicy'
import { diagnosticFromBuildError } from '../../language/editorDiagnostics'
import { presentBuildError } from '../../i18n/kernelErrors'
import { withSelectionSurfaces } from '../../kernel/meshSurfaceGroups'
import { planScenePublication } from '../../app/scenePublication'
import { reconcileCarriedSelection, SceneIntentGenerations } from '../../app/sceneDeltaPublication'
import type { RendererOperationsContext } from './rendererOperationsContext'
/** Publish finished geometry builds to the scene, the renderer and the build statistics. */
export function createGeometryPublisher(context: RendererOperationsContext) {
  // Publication intents are tagged with their document revision; older ones are dropped.
  const publicationGenerations = new SceneIntentGenerations()
  function handleGeometryResponse(response: PublishedGeometryBuild) {
    if (response.status === 'succeeded') context.autoBuildScheduler.observe(response.quality, response.durationMs)
    // The editor revision advances before its debounced preview is submitted.
    // Never publish an older build during that window, even if the coordinator
    // has not seen the replacement job yet.
    if (response.documentRevision !== context.buildGeneration) return
    const snapshot = context.buildSnapshot
    if (
      snapshot?.documentRevision !== response.documentRevision ||
      snapshot.projectKey !== context.options.projectKey.value
    )
      return
    const { source, projectKey } = snapshot
    context.clearSweepViewportPreview()
    context.options.renderDuration.value = response.durationMs

    if (response.status === 'failed') {
      context.options.error.value =
        response.error.code === 'WORKER_TIMEOUT'
          ? context.options.translate('buildTimeout')
          : presentBuildError(response.error, context.options.lang.value, context.options.translate)
      context.options.editorDiagnostic.value = diagnosticFromBuildError(source, response.error)
      return
    }

    const publicationPlan = planGeometryPublication(
      {
        buildGeneration: response.documentRevision,
        source,
        quality: response.quality,
        reduced: response.reduced,
      },
      { buildGeneration: context.buildGeneration, source: context.options.code.value },
    )
    if (!publicationPlan.publish) return
    if (!publicationGenerations.accept(response.documentRevision)) return
    const effectiveQuality = publicationPlan.effectiveQuality

    try {
      const publicationStartedAt = performance.now()
      const displayMeshes = response.meshes.map(withSelectionSurfaces)
      context.options.mainSelectedIndices.value = []
      const sameSourceSnapshot =
        context.options.renderedSource.value !== '' &&
        context.options.renderedSource.value === source &&
        context.options.renderedProjectKey.value === projectKey
      const previousFaceHit = context.renderer?.currentHit
      const previousMeshes = context.options.sceneMeshes.value
      const previousVisibility = context.options.meshVisibility.value
      const previousMeasurement = context.options.measurement.value
      const previousMeasureActive = context.options.measureActive.value
      const publication = planScenePublication({
        previousMeshes,
        previousVisibility,
        previousSelectedIndex: context.options.selectedMesh.value,
        previousIsolated: context.options.isolated.value,
        nextMeshes: displayMeshes,
        sameSourceSnapshot,
      })

      const frameToken = context.nextPerformanceFrameToken++
      context.renderer?.setMeshes(displayMeshes, {
        // Scene-delta path: unchanged entities keep GPU buffers, selection and hover.
        frameToken,
        animate: context.options.renderedSource.value !== '' && !sameSourceSnapshot,
        preserveMeasurement: publication.measurementMayBePreserved,
      })
      context.options.sceneController.publish({
        meshes: displayMeshes,
        visibility: publication.nextVisibility,
        selectedIndex: publication.nextSelectedIndex,
        isolated: publication.nextIsolated,
      })
      context.renderer?.setMeshVisibilityBatch(context.options.meshVisibility.value)
      context.options.sceneController.applyRendererHover(null)
      const previousFaceMesh = previousFaceHit ? previousMeshes[previousFaceHit.meshIndex] : undefined
      if (context.renderer) {
        reconcileCarriedSelection(
          context.renderer,
          publication,
          previousFaceHit && previousFaceMesh ? { mesh: previousFaceMesh, hit: previousFaceHit } : null,
        )
      }
      if (publication.nextSelectedIndex === null)
        context.options.sceneController.applyRendererSelection(null, false, null)
      if (context.mainEditSelection?.source === source) {
        const index =
          context.mainEditSelection.index < 0
            ? displayMeshes.length - 1
            : Math.min(context.mainEditSelection.index, displayMeshes.length - 1)
        context.mainEditSelection = null
        if (index >= 0) context.renderer?.selectMesh(index)
      }
      if (publication.measurementMayBePreserved) {
        // The renderer may rebuild this overlay; retaining the UI value avoids a
        // preview → full flash and lets it restore the exact world-space points.
        context.options.sceneController.setMeasurement(previousMeasurement, previousMeasureActive)
      } else {
        context.options.sceneController.setMeasurement(null, false)
      }
      if (context.fitNextRender) {
        context.renderer?.fitView()
        context.fitNextRender = false
      }
      context.options.meshCount.value = response.meshes.length
      context.options.triangleCount.value = response.meshes.reduce((sum, mesh) => sum + mesh.indices.length / 3, 0)
      context.options.volume.value = response.volume
      context.options.surfaceArea.value = response.surfaceArea
      context.options.warnings.value = response.warnings
      if (context.options.measurements) context.options.measurements.value = response.measurements ?? []
      context.options.renderedProjectKey.value = projectKey
      context.options.renderedSource.value = source
      context.options.renderedQuality.value = effectiveQuality
      context.options.syncSourceHighlightFromEditor()
      context.options.syncSectionRange()
      const publishedAt = performance.now()
      const historyToken = context.performanceHistory.record(
        {
          revision: response.documentRevision,
          quality: response.quality,
          phases: response.timings,
          workerMs: response.durationMs,
          hostMs: response.hostElapsedMs ?? null,
          publicationMs: publishedAt - publicationStartedAt,
          transferBytes: meshTransferables(response.meshes).reduce((sum, buffer) => sum + buffer.byteLength, 0),
          upload: context.renderer?.currentStatus.status === 'ready' ? context.renderer.sceneUploadMetrics : null,
        },
        publishedAt,
      )
      context.pendingPerformanceFrame = { frameToken, historyToken }
      context.performanceSamples.value = context.performanceHistory.snapshot()
      // Auto builds are sequential: request full only after preview proves it
      // used a reduced quality decision. Equivalent models therefore compile
      // exactly once and reduced models retain the warm Worker for their full
      // continuation.
      if (publicationPlan.requestFull && context.options.autoRender.value) context.autoBuildScheduler.promote()
    } catch (caught) {
      context.options.error.value = caught instanceof Error ? caught.message : String(caught)
    }
  }
  return handleGeometryResponse
}
