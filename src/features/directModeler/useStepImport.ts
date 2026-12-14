import { onUnmounted, ref, watch } from 'svet'
import type { UseFileExchangeOptions } from './useFileExchange'

/** Publish a single undoable addition after validating the complete STEP
 * result. Only a cancellable worker import advertises a cancel action. */
export function useStepImport(options: UseFileExchangeOptions) {
  const {
    document,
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
      const { prepareSolidStepImport } = await import('../../kernel/solidStepExchange')
      if (isRestoreDisposed() || !props.open || document.value !== before)
        throw Error('The scene changed during STEP import. Import again to add its bodies.')
      signal.throwIfAborted()
      cancelCommand()
      const imported = await prepareSolidStepImport(text, before, signal, () => {
        stepCancellable.value = true
      })
      stepCancellable.value = false
      signal.throwIfAborted()
      const changed = Error(
        imported.report.retained
          ? 'AP242 original saved, but the scene changed during import. Import again to add its bodies.'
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
          setNotice(
            imported.report.route === 'nurbs-splines'
              ? label(
                  `Объектов NURBS импортировано — ${imported.report.count}. Полюса доступны для редактирования.`,
                  `Imported ${imported.report.count} editable NURBS objects.`,
                )
              : imported.report.retained
                ? label(
                    `AP242: ${imported.report.occurrenceIdentities.length} ${({ one: 'экземпляр', few: 'экземпляра', many: 'экземпляров' } as Record<string, string>)[new Intl.PluralRules('ru').select(imported.report.occurrenceIdentities.length)] ?? 'экземпляра'}; оригинал сохранён.`,
                    `AP242: ${imported.report.occurrenceIdentities.length} occurrence(s); original saved.`,
                  )
                : label('STEP: сетка импортирована.', 'STEP: mesh imported.'),
          )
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
