import { createSolidPreviewWorker } from '../../../kernel/solidPreviewWorker'
import { type SourceWallResult } from '../../../kernel/sourceWallTransport'
import { type SourceWallCoverageResult } from '../../../kernel/sourceWallCoverageTransport'
import { type SourceWallScanResult } from '../../../kernel/sourceWallScanTransport'
import { useSolidStepTools } from '../useSolidStepTools'
import { computed, ref, shallowRef, watch, onUnmounted } from 'svet'

import type { SourceBodyToolsOptions } from '../useSourceBodyTools'

/** Inputs, results and cancellation of the wall thickness check; any input change drops stale results. */
export function useSourceWallState(
  options: SourceBodyToolsOptions,
  selectedSourceBody: ReturnType<typeof useSolidStepTools>['selectedSourceBody'],
) {
  const { document, label, objectSelectable, props } = options
  const sourceWallWorker = createSolidPreviewWorker(),
    sourceWallPending = ref(false),
    sourceWallError = ref('')
  const sourceWallResult = shallowRef<SourceWallResult | null>(null),
    sourceWallOpen = ref(false),
    sourceWallMenuOpen = ref(false)
  const sourceWallCoverageResult = shallowRef<SourceWallCoverageResult | null>(null),
    sourceWallCoverageMode = ref(false)
  const sourceWallScanResult = shallowRef<SourceWallScanResult | null>(null),
    sourceWallScanMode = ref(false)
  const sourceWallGroups = ref<[number[], number[]]>([[], []]),
    sourceWallSide = ref<0 | 1>(0)
  const sourceWallMinimum = ref(1),
    sourceWallTolerance = ref(0.02)
  let sourceWallGeneration = 0
  function cancelSourceWall() {
    sourceWallGeneration++
    sourceWallWorker.cancel()
    sourceWallPending.value = false
  }
  function clearSourceWall() {
    cancelSourceWall()
    sourceWallResult.value = null
    sourceWallScanResult.value = null
    sourceWallCoverageResult.value = null
    sourceWallError.value = ''
  }
  watch(
    () => [document.value, props.open, selectedSourceBody.value],
    () => {
      clearSourceWall()
      sourceWallGroups.value = [[], []]
    },
    { flush: 'sync' },
  )
  watch(
    () => [sourceWallGroups.value, sourceWallMinimum.value, sourceWallTolerance.value, sourceWallOpen.value],
    () => {
      clearSourceWall()
    },
    { deep: true, flush: 'sync' },
  )
  onUnmounted(() => {
    cancelSourceWall()
    sourceWallWorker.dispose()
  })
  function sourceWallFileMenuToggle(e: Event) {
    sourceWallMenuOpen.value = (e.currentTarget as HTMLDetailsElement).open
    if (!sourceWallMenuOpen.value && sourceWallPending.value) cancelSourceWall()
  }
  function toggleSourceWallFace(face: number) {
    if (!selectedSourceBody.value || !objectSelectable(selectedSourceBody.value.id)) return
    const side = sourceWallSide.value,
      other = side === 0 ? 1 : 0
    const groups: [number[], number[]] = [[...sourceWallGroups.value[0]], [...sourceWallGroups.value[1]]]
    groups[side] = groups[side].includes(face)
      ? groups[side].filter(f => f !== face)
      : [...groups[side], face].sort((a, b) => a - b)
    groups[other] = groups[other].filter(f => f !== face)
    sourceWallGroups.value = groups
  }
  const sourceWallInputError = computed(() => {
    if (!Number.isFinite(sourceWallMinimum.value) || sourceWallMinimum.value <= 0)
      return label('Укажите минимальную толщину больше нуля.', 'Enter a minimum thickness greater than zero.')
    if (
      !sourceWallScanMode.value &&
      !sourceWallCoverageMode.value &&
      (!Number.isFinite(sourceWallTolerance.value) || sourceWallTolerance.value <= 0)
    )
      return label('Укажите допуск толщины больше нуля.', 'Enter a thickness tolerance greater than zero.')
    return ''
  })
  return {
    controls: {
      sourceWallPending,
      sourceWallError,
      sourceWallResult,
      sourceWallOpen,
      sourceWallMenuOpen,
      sourceWallCoverageResult,
      sourceWallCoverageMode,
      sourceWallScanResult,
      sourceWallScanMode,
      sourceWallGroups,
      sourceWallSide,
      sourceWallMinimum,
      sourceWallTolerance,
      cancelSourceWall,
      sourceWallFileMenuToggle,
      toggleSourceWallFace,
      sourceWallInputError,
    },
    clearSourceWall,
    worker: sourceWallWorker,
    generation: () => sourceWallGeneration,
  }
}

export type SourceWallControls = ReturnType<typeof useSourceWallState>['controls']
