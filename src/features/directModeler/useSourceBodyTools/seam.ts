import { createSolidPreviewWorker } from '../../../kernel/solidPreviewWorker'
import { type SourceSeamResult } from '../../../kernel/sourceBody'
import { sourceBodyRecordOptions } from '../../../kernel/sourceBodyArchive'
import { useSolidStepTools } from '../useSolidStepTools'
import { computed, ref, shallowRef, watch, onUnmounted } from 'svet'

import type { SourceBodyToolsOptions } from '../useSourceBodyTools'

/** Certify tangency along the selected edge of the selected exact body. */
export function useSourceSeam(
  options: SourceBodyToolsOptions,
  selectedSourceBody: ReturnType<typeof useSolidStepTools>['selectedSourceBody'],
) {
  const {
    document,
    label,
    objectSelectable,
    props,
    isRestoreDisposed,
    restoringDraft,
    sourceDisplayResults,
    sourceEdgeSelection,
  } = options
  const sourceSeamWorker = createSolidPreviewWorker(),
    sourceSeamPending = ref(false),
    sourceSeamError = ref('')
  const sourceSeamResult = shallowRef<SourceSeamResult | null>(null)
  let sourceSeamGeneration = 0
  function cancelSourceSeam() {
    sourceSeamGeneration++
    sourceSeamWorker.cancel()
    sourceSeamPending.value = false
  }
  watch(
    () => [document.value, props.open, sourceEdgeSelection.value],
    () => {
      cancelSourceSeam()
      sourceSeamResult.value = null
      sourceSeamError.value = ''
    },
    { flush: 'sync' },
  )
  onUnmounted(() => {
    cancelSourceSeam()
    sourceSeamWorker.dispose()
  })
  const sourceSeamMessage = computed(() => {
    const result = sourceSeamResult.value
    if (!result) return ''
    if (result.qualified)
      return label('Касательность подтверждена на всём ребре.', 'Tangency is qualified over the whole edge.')
    if (result.endpointLimits?.sides.some(s => s.distinctTangentLimits))
      return label(
        'В концевой точке сходятся разные касательные плоскости: радиус выходит на острую кромку. Для гладкого конца измените переход или обработайте соседние рёбра.',
        'The endpoint has distinct tangent planes: the radius returns to a sharp rim. For a smooth end, change the transition or blend adjacent edges.',
      )
    if (result.reason === 'source-seam-endpoint-normal-unresolved')
      return label(
        'Нормаль на конце ребра не подтверждена. Проверьте концевой переход; повтор с тем же бюджетом не устраняет вырождение.',
        'The endpoint normal is unresolved. Inspect the end transition; repeating the same budget does not resolve a singularity.',
      )
    if (result.reason === 'source-seam-angular-envelope-oblique')
      return label(
        'Касательность в выбранном допуске не подтверждена. Проверьте сопряжение соседних граней.',
        'Tangency within tolerance is unproven. Inspect the adjacent face transition.',
      )
    return label(
      'Проверка участка не завершена. Повторите расчёт или уточните геометрию и лимиты.',
      'The interval check is incomplete. Retry or inspect the geometry and work limits.',
    )
  })
  async function qualifySourceSeam() {
    cancelSourceSeam()
    sourceSeamResult.value = null
    sourceSeamError.value = ''
    const record = selectedSourceBody.value,
      source = document.value,
      selection = sourceEdgeSelection.value,
      generation = sourceSeamGeneration
    const selected = sourceDisplayResults.value[record?.id ?? '']?.edges.find(
      edge => record!.id + ':' + edge.index === selection,
    )
    if (!record || !selected || restoringDraft.value || !props.open || !objectSelectable(record.id)) return
    sourceSeamPending.value = true
    try {
      const {
        faceDisplay: _faceDisplay,
        stepExchange: _stepExchange,
        ...recordOptions
      } = sourceBodyRecordOptions(record)
      const result = await sourceSeamWorker.run({
        kind: 'sourceBodyRestore',
        options: {
          ...recordOptions,
          displaySegments: 0,
          seamQualification: {
            edge: selected.index,
            endpointLimitsExactWork: 100000000,
            limits: { maxSineSquared: 1e-6, cells: 100000, curveSpans: 100000, normalSpans: 100000 },
          },
        },
      })
      if (
        generation !== sourceSeamGeneration ||
        document.value !== source ||
        sourceEdgeSelection.value !== selection ||
        selectedSourceBody.value !== record ||
        !props.open ||
        isRestoreDisposed()
      )
        return
      if (!result.admitted || !result.seamQualification) throw Error(result.diagnostics.reason)
      sourceSeamResult.value = result.seamQualification
    } catch (e) {
      if (generation === sourceSeamGeneration) sourceSeamError.value = e instanceof Error ? e.message : String(e)
    } finally {
      if (generation === sourceSeamGeneration) sourceSeamPending.value = false
    }
  }
  return {
    sourceSeamPending,
    sourceSeamError,
    sourceSeamResult,
    cancelSourceSeam,
    sourceSeamMessage,
    qualifySourceSeam,
  }
}
