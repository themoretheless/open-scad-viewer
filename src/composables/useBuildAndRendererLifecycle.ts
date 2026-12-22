import { buildPerformanceRows, performanceMs } from './useBuildAndRendererLifecycle/performanceRows'
import { createParameterGestures } from './useBuildAndRendererLifecycle/parameterGestures'
import type { RendererOperationsContext } from './useBuildAndRendererLifecycle/rendererOperationsContext'
import type { GeometryProjectSources } from '../kernel/geometryBuildEngine'
import { createRendererOperations } from './useBuildAndRendererLifecycle/rendererOperations'
import { computed, shallowRef, type ComputedRef, type Ref, type ShallowRef, type WritableComputedRef } from 'svet'
import type { GeometryQuality } from '../core/build'
import { type MeshData } from '../core/mesh'
import { AutoBuildScheduler } from '../app/autoBuildScheduler'
import { BuildCoordinator, type BuildCoordinatorState } from '../app/buildCoordinator'
import { BuildPerformanceHistory, type BuildPerformanceSample } from '../app/buildPerformance'
import type { CameraState } from '../render/cameraHistory'
import { type EditorDiagnostic } from '../language/editorDiagnostics'
import type {
  DisplayMode,
  DistanceMeasurement,
  PickHit,
  RendererLifecycleEvent,
  SelectionMode,
  ShadingModel,
} from '../render/rendererContracts'
import { RendererRecoveryGate } from '../render/rendererRecoveryGate'
import type { SceneController } from '../app/sceneController'
import type { ViewportController } from '../render/viewportController'
import { WebGPURenderer } from '../render/webgpuRenderer'
import type { Language } from '../i18n/appStrings'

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

export interface UseBuildAndRendererLifecycleOptions {
  canvasRef: Ref<HTMLCanvasElement | null>
  code: Ref<string>
  /** Multi-file project context for `include` / `use`, or `undefined` for a single document. */
  project?: () => GeometryProjectSources | undefined
  lang: Ref<Language>
  autoRender: Ref<boolean>
  sourceViewportVisible: ComputedRef<boolean>
  viewportController: ViewportController
  sceneController: SceneController<PickHit>
  sceneMeshes: WritableComputedRef<MeshData[]>
  meshVisibility: WritableComputedRef<boolean[]>
  selectedMesh: WritableComputedRef<number | null>
  selectedHit: WritableComputedRef<PickHit | null>
  isolated: WritableComputedRef<boolean>
  measurement: ComputedRef<DistanceMeasurement | null>
  measureActive: ComputedRef<boolean>
  displayMode: Ref<DisplayMode>
  shadingModel: Ref<ShadingModel>
  matcapId: Ref<string>
  envId: Ref<string>
  shadowsEnabled: Ref<boolean>
  renderThemeId: Ref<string>
  selectionMode: Ref<SelectionMode>
  gridVisible: Ref<boolean>
  gridStep: Ref<number>
  error: Ref<string>
  editorDiagnostic: Ref<EditorDiagnostic | null>
  measurements?: Ref<import('../core/build').GeometryMeasurement[]>
  warnings: Ref<string[]>
  meshCount: Ref<number>
  triangleCount: Ref<number>
  volume: Ref<number>
  surfaceArea: Ref<number>
  renderDuration: Ref<number>
  rendering: Ref<boolean>
  renderingQuality: Ref<GeometryQuality>
  renderedQuality: Ref<GeometryQuality>
  renderedSource: Ref<string>
  projectKey: Readonly<Ref<string>>
  renderedProjectKey: Ref<string>
  gpuOk: Ref<boolean>
  rendererInitializing: Ref<boolean>
  rendererUnavailableMessage: Ref<string>
  mainSelectedIndices: Ref<number[]>
  mainShiftSelection: Ref<boolean>
  sweepViewportProgress: Ref<SweepViewportProgressSnapshot | null>
  defaultMaterialState: () => Parameters<WebGPURenderer['setDefaultMaterial']>[0]
  effectiveCanvasColor: () => [number, number, number]
  applySection: () => void
  syncSectionRange: () => void
  syncSourceHighlightFromEditor: () => void
  syncCameraState: (camera: CameraState) => void
  isComponentActive: () => boolean
  showNotice: (message: string) => void
  translate: (key: string) => string
}

export interface RendererRecoveryNavigationSnapshot {
  camera: CameraState
  history: ReturnType<WebGPURenderer['getCameraHistorySnapshot']>
}

type SweepPreview = Parameters<NonNullable<ConstructorParameters<typeof BuildCoordinator>[0]['onSweepPreview']>>[0]

function sweepProgress(preview: SweepPreview) {
  return {
    sections: preview.sections,
    deviation: preview.sampledControlDeviation,
    budget: preview.budget,
    profileRegularityCertified: preview.profileRegularityCertified,
    wallRegularityCertified: preview.wallRegularityCertified,
    certifiedErrorUpper: preview.certifiedErrorUpper,
    continuousErrorUpper: preview.continuousErrorUpper,
    phaseResolved: preview.phaseResolved,
    frameTransportCertified: preview.frameTransportCertified,
  }
}

function unbindRendererCallbacks(renderer: WebGPURenderer) {
  renderer.onSelectionChange = null
  renderer.onHoverChange = null
  renderer.onMeasurementChange = null
  renderer.onCameraHistoryChange = null
  renderer.onCameraChange = null
  renderer.onStatusChange = null
  renderer.onFrameSubmitted = null
}

const NO_BUILDS = { builds: 0, superseded: 0, workerStarts: 0, hardRestarts: 0 }

function addBuildCounters(a: typeof NO_BUILDS, b: typeof NO_BUILDS): typeof NO_BUILDS {
  return {
    builds: a.builds + b.builds,
    superseded: a.superseded + b.superseded,
    workerStarts: a.workerStarts + b.workerStarts,
    hardRestarts: a.hardRestarts + b.hardRestarts,
  }
}

export function useBuildAndRendererLifecycle(options: UseBuildAndRendererLifecycleOptions) {
  let buildSnapshot: RendererOperationsContext['buildSnapshot'] = null
  const { initializeViewportRenderer, recoverRenderer, handleGeometryResponse } = createRendererOperations({
    get buildSnapshot() {
      return buildSnapshot
    },
    get options() {
      return options
    },
    get renderer() {
      return renderer
    },
    set renderer(value: typeof renderer) {
      renderer = value
    },
    get mainPreviewActive() {
      return mainPreviewActive
    },
    set mainPreviewActive(value: typeof mainPreviewActive) {
      mainPreviewActive = value
    },
    get mainPreserveGroup() {
      return mainPreserveGroup
    },
    set mainPreserveGroup(value: typeof mainPreserveGroup) {
      mainPreserveGroup = value
    },
    get pendingPerformanceFrame() {
      return pendingPerformanceFrame
    },
    set pendingPerformanceFrame(value: typeof pendingPerformanceFrame) {
      pendingPerformanceFrame = value
    },
    get performanceHistory() {
      return performanceHistory
    },
    get performanceSamples() {
      return performanceSamples
    },
    get handleRendererStatus() {
      return handleRendererStatus
    },
    get rendererRecoveryGate() {
      return rendererRecoveryGate
    },
    get autoBuildScheduler() {
      return autoBuildScheduler
    },
    get buildGeneration() {
      return buildGeneration
    },
    set buildGeneration(value: typeof buildGeneration) {
      buildGeneration = value
    },
    get clearSweepViewportPreview() {
      return clearSweepViewportPreview
    },
    get nextPerformanceFrameToken() {
      return nextPerformanceFrameToken
    },
    set nextPerformanceFrameToken(value: typeof nextPerformanceFrameToken) {
      nextPerformanceFrameToken = value
    },
    get mainEditSelection() {
      return mainEditSelection
    },
    set mainEditSelection(value: typeof mainEditSelection) {
      mainEditSelection = value
    },
    get fitNextRender() {
      return fitNextRender
    },
    set fitNextRender(value: typeof fitNextRender) {
      fitNextRender = value
    },
  })

  let renderer: WebGPURenderer | null = null
  let buildCoordinator: BuildCoordinator | null = null
  let buildGeneration = 0
  let fitNextRender = false
  let mainPreserveGroup = false
  let mainPreviewActive = false
  let sweepViewportActive = false
  let mainEditSelection: { source: string; index: number } | null = null
  let nextPerformanceFrameToken = 1
  let previousBuildCounters = NO_BUILDS
  let pendingPerformanceFrame: { frameToken: number; historyToken: number } | null = null
  let rendererErrorMessage = ''

  const rendererRecoveryGate = new RendererRecoveryGate()
  const performanceHistory = new BuildPerformanceHistory()
  const performanceSamples: ShallowRef<BuildPerformanceSample[]> = shallowRef([])
  const buildCounters = shallowRef(NO_BUILDS)

  const performanceLast = computed(() => performanceSamples.value.at(-1))
  const performanceRows = computed(() => buildPerformanceRows(performanceSamples.value.at(-1), options.lang.value))

  const autoBuildScheduler = new AutoBuildScheduler({
    build: quality => {
      if (options.isComponentActive() && options.autoRender.value) doRender(quality)
    },
    edit: () => renderer?.previewCsgSource(options.code.value),
  })

  function getRenderer(): WebGPURenderer | null {
    return renderer
  }

  function markFitNextRender() {
    fitNextRender = true
  }

  function advanceBuildGeneration(recordEditAt?: number): number {
    buildGeneration++
    if (recordEditAt !== undefined) {
      performanceHistory.edited(buildGeneration, recordEditAt)
    }
    return buildGeneration
  }

  function setMainEditSelection(selection: { source: string; index: number } | null) {
    mainEditSelection = selection
  }

  function mainSelectMany(indices: number[]) {
    options.mainSelectedIndices.value = indices
    mainPreserveGroup = true
    try {
      renderer?.selectMesh(indices[0] ?? null)
    } finally {
      mainPreserveGroup = false
    }
  }

  function previewMainGeometry(meshes: MeshData[] | null) {
    if (meshes) {
      mainPreviewActive = true
      renderer?.setMeshes(meshes)
    } else if (mainPreviewActive) {
      try {
        renderer?.setMeshes(options.sceneMeshes.value)
        renderer?.setMeshVisibilityBatch(options.meshVisibility.value)
        renderer?.selectMesh(options.selectedMesh.value)
      } finally {
        mainPreviewActive = false
      }
    }
  }

  function clearSweepViewportPreview() {
    options.sweepViewportProgress.value = null
    if (sweepViewportActive) {
      previewMainGeometry(null)
      sweepViewportActive = false
    }
  }

  function scheduleRender(delay?: number) {
    autoBuildScheduler.edited(delay === 0)
  }

  function cancelAutoBuild() {
    autoBuildScheduler.cancel()
  }

  const { beginParameterGesture, endParameterGesture, commitParameterControl } = createParameterGestures(
    autoBuildScheduler,
    options.autoRender,
    options.isComponentActive,
  )

  function handleRendererStatus(instance: WebGPURenderer, event: RendererLifecycleEvent) {
    if (renderer !== instance) return
    if (event.status === 'device-lost') {
      options.showNotice(options.translate('gpuLost'))
      if (rendererRecoveryGate.registerDeviceLoss() === 'start') void recoverRenderer(instance)
    } else if (event.status === 'error') {
      rendererErrorMessage = `${options.translate('rendererError')}: ${event.error.message}`
      if (!options.rendering.value) options.error.value = rendererErrorMessage
    } else if (event.status === 'ready' && rendererErrorMessage && options.error.value === rendererErrorMessage) {
      options.error.value = ''
      rendererErrorMessage = ''
    }
  }

  function destroySourceViewportRenderer() {
    renderer?.destroy()
    renderer = null
    options.gpuOk.value = false
  }

  function disposeRendererAndBuildCoordinator() {
    options.viewportController.invalidateRecovery()
    rendererRecoveryGate.reset()
    autoBuildScheduler.cancel()
    buildCoordinator?.dispose()
    buildCoordinator = null
    if (renderer) unbindRendererCallbacks(renderer)
    renderer?.destroy()
    renderer = null
  }

  function startBuildCoordinator() {
    if (buildCoordinator) return
    buildCoordinator = new BuildCoordinator({
      selectionSurfaces: true,
      workerFactory: () => new Worker(new URL('../workers/geometry.worker.ts', import.meta.url), { type: 'module' }),
      // Real Worker events already own their buffers; skip the same-realm snapshot.
      snapshotEvents: false,
      // The parser cancels cooperatively at its yield points (every ~50ms), so a
      // superseded build normally reports `cancelled` well inside this grace
      // window and the warm worker keeps its initialized WASM.
      // The grace timer stays as the hard boundary for statements that never
      // reach a yield point.
      supersedeGraceMs: 300,
      onPublish: handleGeometryResponse,
      onSweepPreview: preview => {
        if (preview.documentRevision !== buildGeneration || !renderer) return
        if (mainPreviewActive && !sweepViewportActive) return
        previewMainGeometry(preview.meshes)
        sweepViewportActive = true
        options.sweepViewportProgress.value = sweepProgress(preview)
      },
      workerSilenceTimeoutMs: 30_000,
      onWorkerRestart: () => options.showNotice(options.translate('workerRestarted')),
      onStateChange: handleBuildState,
    })
  }

  function doRender(quality: GeometryQuality = 'full') {
    autoBuildScheduler.cancelPending()
    try {
      startBuildCoordinator()
      const documentRevision = buildGeneration
      const source = options.code.value
      buildSnapshot = { documentRevision, source, projectKey: options.projectKey.value }
      buildCoordinator!.requestBuild({ documentRevision, source, quality, project: options.project?.() })
    } catch (caught) {
      handleWorkerError(caught)
      return
    }
    options.error.value = ''
    options.editorDiagnostic.value = null
    options.warnings.value = []
    if (options.measurements) options.measurements.value = []
  }

  function handleBuildState(state: BuildCoordinatorState) {
    if (state.status !== 'building') clearSweepViewportPreview()
    if (buildCoordinator) buildCounters.value = addBuildCounters(previousBuildCounters, buildCoordinator.diagnostics)
    options.rendering.value = state.status === 'building'
    autoBuildScheduler.setBuilding(options.rendering.value)
    if (state.requestedQuality) options.renderingQuality.value = state.requestedQuality
    if (!options.rendering.value && rendererErrorMessage && !options.error.value)
      options.error.value = rendererErrorMessage
  }

  function cancelGeometryBuild() {
    autoBuildScheduler.cancel()
    buildCoordinator?.cancel('user')
    options.showNotice(options.translate('buildCancelled'))
  }

  function handleWorkerError(caught?: unknown) {
    options.rendering.value = false
    buildCoordinator?.dispose()
    previousBuildCounters = { ...buildCounters.value }
    buildCoordinator = null
    options.error.value =
      caught instanceof Error
        ? `${options.translate('workerError')}: ${caught.message}`
        : options.translate('workerError')
  }

  return {
    getRenderer,
    performanceSamples,
    performanceLast,
    performanceMs,
    performanceRows,
    buildCounters,
    markFitNextRender,
    advanceBuildGeneration,
    setMainEditSelection,
    mainSelectMany,
    previewMainGeometry,
    clearSweepViewportPreview,
    scheduleRender,
    cancelAutoBuild,
    beginParameterGesture,
    endParameterGesture,
    commitParameterControl,
    initializeViewportRenderer,
    destroySourceViewportRenderer,
    disposeRendererAndBuildCoordinator,
    startBuildCoordinator,
    doRender,
    cancelGeometryBuild,
  }
}
