import { computed, ref, type ComputedRef, type Ref, type ShallowRef } from 'svet'
import type { DirectBody, DirectDocument } from '../../app/directModeling'
import type { SolidStepExportPreview, SolidStepExportScope } from '../../kernel/solidStepExchange'

export interface StepExportPreviewOptions {
  document: ShallowRef<DirectDocument>
  selectedBody: ComputedRef<DirectBody | undefined>
  open: () => boolean
  disposed: () => boolean
  projectDownloadBusy: ComputedRef<boolean>
  sourceStepPending: Ref<boolean>
  error: Ref<string>
  label: (ru: string, en: string) => string
  runExport: (name: string, run: (signal: AbortSignal) => Promise<string>) => Promise<void> | undefined
}

/** Preflight dialog state for Solid STEP exports that write a geometry copy. */
export function useStepExportPreview(options: StepExportPreviewOptions) {
  const preview = ref<SolidStepExportPreview | null>(null)
  let pending: { name: string; run: (signal: AbortSignal) => Promise<string> } | null = null
  let requestGeneration = 0

  function clear() {
    requestGeneration++
    pending = null
    preview.value = null
  }
  function cancel() {
    clear()
    options.error.value = ''
  }
  const warning = computed(() => {
    const current = preview.value
    if (!current) return ''
    const { label } = options
    const parts: string[] = []
    for (const loss of current.losses) {
      if (loss.code === 'shared-definition')
        parts.push(
          label(
            'общее определение: экземпляры станут независимыми телами',
            'shared definition: occurrences become independent bodies',
          ),
        )
      else if (loss.code === 'assembly-structure')
        parts.push(label('структура сборки и связи вхождений', 'assembly structure and occurrence links'))
      else if (loss.code === 'other-bodies')
        parts.push(label('остальные тела документа', 'the other bodies in the document'))
      else if (loss.code === 'source-metadata')
        parts.push(
          label('метаданные исходника (PMI, стили, представление)', 'source metadata (PMI, styles, presentation)'),
        )
    }
    return (
      label(
        'Экспорт запишет явную копию геометрии и потеряет: ',
        'The export writes an explicit geometry copy and will lose: ',
      ) +
      parts.join('; ') +
      '. ' +
      label('Сохранённый оригинал не изменится.', 'The saved original stays unchanged.')
    )
  })

  function request(scope: SolidStepExportScope, name: string, run: (signal: AbortSignal) => Promise<string>) {
    clear()
    if (options.projectDownloadBusy.value || options.sourceStepPending.value || !options.open() || options.disposed())
      return
    const generation = requestGeneration
    const snapshot = options.document.value
    return (async () => {
      const { previewSolidStepExport } = await import('../../kernel/solidStepExchange')
      if (
        generation !== requestGeneration ||
        options.document.value !== snapshot ||
        !options.open() ||
        options.disposed() ||
        options.sourceStepPending.value ||
        options.projectDownloadBusy.value
      )
        return
      const next = previewSolidStepExport(snapshot, scope, options.selectedBody.value?.id)
      if (!next.losses.length) return options.runExport(name, run)
      pending = { name, run }
      preview.value = next
    })()
  }
  function confirm() {
    const current = pending
    clear()
    if (!current) return
    return options.runExport(current.name, current.run)
  }
  return { preview, warning, request, confirm, cancel, clear }
}
