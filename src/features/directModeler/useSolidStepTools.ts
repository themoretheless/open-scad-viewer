import { splineSelection } from '../../app/directSplineSelection'
import { computed, ref, watch, onUnmounted, type Ref, type ShallowRef, type ComputedRef } from 'svet'
import { createSolidPreviewWorker } from '../../kernel/solidPreviewWorker'
import { sourceBodyRecordOptions } from '../../kernel/sourceBodyArchive'
import { presentKernelError } from '../../i18n/kernelErrors'
import type { DirectBody, DirectDocument } from '../../app/directModeling'
import type { SourceBodyRecord } from '../../kernel/sourceBodyArchive'
import { useStepExportPreview } from './stepExportPreview'
import { download } from './helpers'

interface SourceStepExportOptions {
  worker: ReturnType<typeof createSolidPreviewWorker>
  document: ShallowRef<DirectDocument>
  selectedSourceBody: ComputedRef<SourceBodyRecord | undefined>
  restoringDraft: Ref<boolean>
  open: () => boolean
  disposed: () => boolean
  pending: Ref<boolean>
  error: Ref<string>
  cancel: () => void
  generation: () => number
  tolerance: number
}

async function exportSourceStepRequest(options: SourceStepExportOptions) {
  options.cancel()
  options.error.value = ''
  const record = options.selectedSourceBody.value,
    source = options.document.value,
    generation = options.generation()
  if (!record || options.restoringDraft.value || !options.open()) return
  options.pending.value = true
  try {
    const { faceDisplay: _faceDisplay, ...recordOptions } = sourceBodyRecordOptions(record)
    const stepOptions = {
      ...recordOptions,
      displaySegments: 0,
      stepExchange: {
        toleranceMm: options.tolerance,
        trimWork: 10_000_000,
        limits: {
          rootChecks: 100000,
          mappingCells: 100000,
          replayMappingPerUse: 100000,
          exactWork: 100_000_000,
          driverCells: 100000,
          spans: 100000,
          endpoints: 100000,
        },
      },
    }
    const result = await options.worker.run({ kind: 'sourceBodyRestore', options: stepOptions })
    if (
      generation !== options.generation() ||
      options.document.value !== source ||
      options.selectedSourceBody.value !== record ||
      !options.open() ||
      options.disposed()
    )
      return
    if (!result.admitted) throw Error(result.diagnostics.reason)
    const step = result.stepExchange
    if (!step?.prepared) throw Error(step?.reason ?? 'source-step-preparation-unproven')
    download(step.text, record.name.replace(/[^a-zA-Z0-9_-]/g, '_') + '.step')
  } catch (error) {
    if (generation === options.generation())
      options.error.value = error instanceof Error ? error.message : String(error)
  } finally {
    if (generation === options.generation()) options.pending.value = false
  }
}

export interface StepToolsOptions {
  document: ShallowRef<DirectDocument>
  error: Ref<string>
  label: (a: string, b: string) => string
  props: Readonly<{ open: boolean }>
  isRestoreDisposed: () => boolean
  projectDownloadBusy: ComputedRef<boolean>
  restoringDraft: Ref<boolean>
  selectedBody: ComputedRef<DirectBody | undefined>
  selectedIds?: ComputedRef<string[]>
  sourceEdgeSelection: Ref<string>
}

/** One cancellable STEP export at a time. Never publish a result after editing, closing or changing selection. */
export function useSolidStepTools(context: StepToolsOptions) {
  const {
    document,
    error,
    label,
    props,
    isRestoreDisposed,
    projectDownloadBusy,
    restoringDraft,
    selectedBody,
    sourceEdgeSelection,
  } = context
  const sourceStepWorker = createSolidPreviewWorker(),
    sourceStepPending = ref(false),
    sourceStepError = ref(''),
    sourceStepTolerance = ref(1e-7)
  const selectedSplineKind = computed(() => splineSelection(document.value, context.selectedIds?.value ?? [])?.kind)
  const selectedSourceBody = computed(() =>
    (document.value.sourceBodies ?? []).find(record => sourceEdgeSelection.value.startsWith(record.id + ':')),
  )
  let controller: AbortController | undefined
  let sourceStepGeneration = 0
  function cancelSourceStep() {
    sourceStepGeneration++
    controller?.abort()
    controller = undefined
    sourceStepWorker.cancel()
    sourceStepPending.value = false
  }
  const stepExport = useStepExportPreview({
    document,
    selectedBody,
    open: () => props.open,
    disposed: isRestoreDisposed,
    projectDownloadBusy,
    sourceStepPending,
    error,
    label,
    runExport: (name, run) => runExport(name, run),
  })
  watch(
    () => [
      document.value,
      props.open,
      selectedBody.value,
      context.selectedIds?.value,
      sourceEdgeSelection.value,
      sourceStepTolerance.value,
    ],
    () => {
      cancelSourceStep()
      stepExport.clear()
      sourceStepError.value = ''
    },
    { flush: 'sync' },
  )
  onUnmounted(() => {
    cancelSourceStep()
    stepExport.clear()
    sourceStepWorker.dispose()
  })
  function exportSourceStep() {
    return exportSourceStepRequest({
      worker: sourceStepWorker,
      document,
      selectedSourceBody,
      restoringDraft,
      open: () => props.open,
      disposed: isRestoreDisposed,
      pending: sourceStepPending,
      error: sourceStepError,
      cancel: cancelSourceStep,
      generation: () => sourceStepGeneration,
      tolerance: sourceStepTolerance.value,
    })
  }

  async function runExport(name: string, run: (signal: AbortSignal) => Promise<string>) {
    if (projectDownloadBusy.value || sourceStepPending.value || !props.open || isRestoreDisposed()) return
    cancelSourceStep()
    const generation = sourceStepGeneration
    controller = new AbortController()
    sourceStepPending.value = true
    sourceStepError.value = ''
    error.value = ''
    try {
      const text = await run(controller.signal)
      if (generation === sourceStepGeneration && props.open && !isRestoreDisposed()) download(text, name, 'model/step')
    } catch (e) {
      if (generation === sourceStepGeneration)
        error.value = presentKernelError(e, label('ru', 'en') === 'ru' ? 'ru' : 'en').message
    } finally {
      if (generation === sourceStepGeneration) {
        sourceStepPending.value = false
        controller = undefined
      }
    }
  }
  function exportStepCurrent() {
    const body = selectedBody.value,
      units = document.value.units
    if (!body) return
    return stepExport.request('body', 'edited-body.step', async signal => {
      const { exportSolidStepCurrent } = await import('../../kernel/solidStepExchange')
      return exportSolidStepCurrent(body, units, signal)
    })
  }
  function exportStepSplines() {
    const snapshot = document.value,
      ids = [...(context.selectedIds?.value ?? [])],
      kind = selectedSplineKind.value
    if (!kind) return
    return runExport('nurbs-' + kind + '.step', async signal => {
      const { exportSolidSplines } = await import('../../kernel/solidStepSplines')
      return exportSolidSplines(snapshot, ids, signal)
    })
  }
  function exportStepAssembly() {
    const source = document.value
    return stepExport.request('assembly', 'edited-scene.step', async signal => {
      const { exportSolidStepAssembly } = await import('../../kernel/solidStepAssembly')
      return exportSolidStepAssembly(source, signal)
    })
  }
  function exportStepOriginal() {
    if (restoringDraft.value) return
    return stepExport.request('original', 'retained-model.step', async signal => {
      const { exportSolidStepOriginal } = await import('../../kernel/solidStepExchange')
      signal.throwIfAborted()
      return exportSolidStepOriginal()
    })
  }
  return {
    sourceStepPending,
    sourceStepError,
    sourceStepTolerance,
    selectedSourceBody,
    cancelSourceStep,
    exportSourceStep,
    exportStepCurrent,
    selectedSplineKind,
    exportStepSplines,
    exportStepAssembly,
    exportStepOriginal,
    stepExportPreview: stepExport.preview,
    stepExportWarning: stepExport.warning,
    confirmStepExport: stepExport.confirm,
    cancelStepExport: stepExport.cancel,
  }
}
