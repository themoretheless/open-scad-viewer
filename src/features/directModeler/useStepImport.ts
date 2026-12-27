import { onUnmounted, ref, watch } from 'svet'
import { cadCancel } from '../../app/cadProgress'
import type { UseFileExchangeOptions } from './useFileExchange'

/** Publish a single undoable addition after validating the complete STEP
 * result. The worker prepares it, so the window answers and the import can be cancelled until the
 * project takes the result. */
export function useStepImport(options: UseFileExchangeOptions) {
  const {
    document,
    history,
    props,
    label,
    isRestoreDisposed,
    error,
    setNotice,
    cancelCommand,
    commitInWorker,
    operation,
    advancedOp,
    subtract,
    boxSelect,
    pickObject,
    fit,
  } = options
  const stepInput = ref<HTMLInputElement>()
  const stepBusy = ref(false)
  const stepCancellable = ref(false)
  let importing: AbortController | undefined
  function cancelStepImport() {
    importing?.abort()
    stepCancellable.value = false
  }
  watch(
    () => props.open,
    open => {
      if (!open) cancelStepImport()
    },
    { flush: 'sync' },
  )
  onUnmounted(cancelStepImport)
  watch(stepCancellable, can => (cadCancel.value = can ? cancelStepImport : null), { flush: 'sync' })
  async function importStep(event: Event) {
    const input = event.target as HTMLInputElement,
      file = input.files?.[0]
    if (stepBusy.value) {
      input.value = ''
      return
    }
    const before = document.value
    importing = new AbortController()
    const { signal } = importing
    stepBusy.value = true
    error.value = ''
    setNotice('')
    try {
      if (!file) return
      if (file.size > 16 * 1024 * 1024) throw Error('STEP file exceeds 16 MiB.')
      const text = await file.text()
      const [{ importStepInWorker }, { stepImportNotice }] = await Promise.all([
        import('../../kernel/retainedCadClient'),
        import('../../kernel/solidStepExchange'),
      ])
      if (isRestoreDisposed() || !props.open || document.value !== before)
        throw Error('The scene changed during STEP import. Import again to add its bodies.')
      signal.throwIfAborted()
      cancelCommand()
      stepCancellable.value = true
      const imported = await importStepInWorker(text, before, {
        signal,
        documentDelta: () => history.canonicalText(before),
      })
      stepCancellable.value = false
      signal.throwIfAborted()
      const changed = Error(
        imported.report.retained || imported.originalFile
          ? 'STEP original saved, but the scene changed during import. Import again to add its bodies.'
          : 'The scene changed during STEP import. Import again to add its bodies.',
      )
      if (isRestoreDisposed() || !props.open || document.value !== before) throw changed
      await commitInWorker(
        () => {
          signal.throwIfAborted()
          // A commit queued ahead of this one would be overwritten by the prepared document.
          if (document.value !== before) throw changed
          return imported.document
        },
        () => {
          operation.value = null
          advancedOp.value = null
          subtract.value = null
          boxSelect.value = false
          pickObject(imported.selected, '3d')
          fit('3d')
          setNotice(label(...stepImportNotice(before, imported)))
        },
      )
    } catch (e) {
      if (!signal.aborted) error.value = e instanceof Error ? e.message : String(e)
    } finally {
      importing = undefined
      stepCancellable.value = false
      stepBusy.value = false
      input.value = ''
    }
  }

  return { stepInput, stepBusy, stepCancellable, cancelStepImport, importStep }
}
