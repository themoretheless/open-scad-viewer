import { splineSelection } from '../../app/directSplineSelection'
import { computed, ref, shallowRef, watch, onUnmounted, type Ref, type ShallowRef, type ComputedRef } from 'svet'
import { createSolidPreviewWorker } from '../../kernel/solidPreviewWorker'
import { sourceBodyRecordOptions } from '../../kernel/sourceBodyArchive'
import { presentKernelError } from '../../i18n/kernelErrors'
import type { DirectBody, DirectDocument } from '../../app/directModeling'
import type { StepLoss } from '../../kernel/stepExportLosses'
import type { SourceBodyRecord } from '../../kernel/sourceBodyArchive'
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
  /** A written STEP that waits for the user's consent to its losses. */
  const stepQuestion = shallowRef<{ text: string; name: string; losses: readonly StepLoss[] } | null>(null)
  let sourceStepGeneration = 0
  function cancelSourceStep() {
    sourceStepGeneration++
    controller?.abort()
    controller = undefined
    sourceStepWorker.cancel()
    sourceStepPending.value = false
    stepQuestion.value = null
  }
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
      sourceStepError.value = ''
    },
    { flush: 'sync' },
  )
  onUnmounted(() => {
    cancelSourceStep()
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

  function saveQuestionedStep() {
    const question = stepQuestion.value
    stepQuestion.value = null
    if (question) download(question.text, question.name, 'model/step')
  }

  async function runExport(
    name: string,
    run: (signal: AbortSignal) => Promise<string>,
    lossesOf?: (text: string) => Promise<readonly StepLoss[]>,
  ) {
    if (projectDownloadBusy.value || sourceStepPending.value || !props.open || isRestoreDisposed()) return
    cancelSourceStep()
    const generation = sourceStepGeneration
    controller = new AbortController()
    sourceStepPending.value = true
    sourceStepError.value = ''
    error.value = ''
    try {
      const text = await run(controller.signal)
      const losses = (await lossesOf?.(text)) ?? []
      if (generation !== sourceStepGeneration || !props.open || isRestoreDisposed()) return
      if (losses.length) stepQuestion.value = { text, name, losses }
      else download(text, name, 'model/step')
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
      source = document.value
    if (!body) return
    return runExport(
      'edited-body.step',
      async signal => {
        const [{ exportSolidStepCurrent }, { drawingJournals }] = await Promise.all([
          import('../../kernel/solidStepExchange'),
          import('../../kernel/drawingThreads'),
        ])
        return exportSolidStepCurrent(body, source.units, signal, drawingJournals(source, [body])[0])
      },
      async () => (await import('../../kernel/stepExportLosses')).stepBodyLosses(source, body),
    )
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
    return runExport(
      'edited-scene.step',
      async signal => {
        const { exportSolidStepAssembly } = await import('../../kernel/solidStepAssembly')
        // Drawings have no place in the assembly; the question before saving names them.
        return exportSolidStepAssembly({ ...source, sketches: [], curves: [], surfaces: [] }, signal)
      },
      async text => (await import('../../kernel/stepExportLosses')).stepAssemblyLosses(source, text),
    )
  }
  function exportStepOriginal() {
    if (restoringDraft.value) return
    const units = document.value.units
    return runExport('retained-model.step', async signal => {
      const { exportSolidStepOriginal } = await import('../../kernel/solidStepExchange')
      signal.throwIfAborted()
      return exportSolidStepOriginal(units)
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
    stepQuestion,
    saveQuestionedStep,
  }
}
