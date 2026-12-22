import { useSolidStepTools } from '../useSolidStepTools'
import { computed } from 'svet'

import type { SourceBodyToolsOptions } from '../useSourceBodyTools'
import type { SourceWallControls } from './wallState'

/** Face colours, the measured chord and the verdict text of the wall thickness check. */
export function useSourceWallDisplay(
  options: SourceBodyToolsOptions,
  selectedSourceBody: ReturnType<typeof useSolidStepTools>['selectedSourceBody'],
  controls: SourceWallControls,
) {
  const { label, objectInView, project, sourceDisplayResults, isExpressionFaceHighlighted } = options
  const { sourceWallOpen, sourceWallResult, sourceWallScanResult, sourceWallCoverageResult, sourceWallGroups } =
    controls
  const sourceWallFaces = computed(() =>
    Array.from({ length: sourceDisplayResults.value[selectedSourceBody.value?.id ?? '']?.faceCount ?? 0 }, (_, i) => i),
  )
  const sourceWallUnprovenFaces = computed(() => {
    const faces = new Set<number>()
    for (const pair of sourceWallCoverageResult.value?.pairs ?? [])
      if (!pair.proven) {
        faces.add(pair.faces[0])
        faces.add(pair.faces[1])
      }
    return faces
  })
  function sourceWallFaceUncertain(body: string, face: number) {
    return (
      sourceWallOpen.value &&
      body === selectedSourceBody.value?.id &&
      (!!sourceWallResult.value?.clearance.uncertainFaces?.includes(face) ||
        !!(
          sourceWallCoverageResult.value &&
          (!sourceWallCoverageResult.value.enumerationComplete || sourceWallUnprovenFaces.value.has(face))
        ) ||
        !!(
          sourceWallScanResult.value?.thinFound &&
          sourceWallScanResult.value.witness?.endpoints.some(e => e.face === face)
        ))
    )
  }
  function sourceWallFaceFill(body: string, face: number) {
    if (isExpressionFaceHighlighted(body, face)) return '#ff825e'
    if (!sourceWallOpen.value || body !== selectedSourceBody.value?.id) return '#77b8b0'
    if (sourceWallFaceUncertain(body, face)) return '#ff9977'
    return sourceWallGroups.value[0].includes(face)
      ? '#58c4f2'
      : sourceWallGroups.value[1].includes(face)
        ? '#dfacff'
        : '#77b8b0'
  }
  const sourceWallMeasurement = computed(() => {
    const record = selectedSourceBody.value,
      r = sourceWallResult.value,
      scan = sourceWallScanResult.value,
      w = scan?.witness ?? r?.witness
    if (!sourceWallOpen.value || !record || !objectInView(record.id) || (!scan && !r?.qualified) || !w) return null
    const endpoints = w.endpoints.map(e => {
      const center = project(
        e.worldMm.map(q => q[0] / 2 + q[1] / 2),
        '3d',
      )
      const corners = Array.from({ length: 8 }, (_, k) =>
        project(
          e.worldMm.map((q, i) => q[(k >> i) & 1]!),
          '3d',
        ),
      )
      const x = Math.min(...corners.map(p => p[0])),
        y = Math.min(...corners.map(p => p[1]))
      return {
        face: e.face,
        center,
        x,
        y,
        width: Math.max(...corners.map(p => p[0])) - x,
        height: Math.max(...corners.map(p => p[1])) - y,
        bounds: e.worldMm,
      }
    })
    if (endpoints.some(e => ![...e.center, e.x, e.y, e.width, e.height].every(Number.isFinite))) return null
    return {
      endpoints,
      points: endpoints.map(e => e.center.join(',')).join(' '),
      interval: scan ? w.lengthMm : r!.intervalMm,
    }
  })
  const sourceWallMessage = computed(() => {
    const r = sourceWallResult.value
    if (!r) return ''
    if (r.qualified)
      return r.converged
        ? label(
            'Толщина между выбранными сторонами подтверждена.',
            'Thickness between the selected sides is qualified.',
          )
        : label(
            'Интервал толщины подтверждён, но заданный допуск ещё не достигнут.',
            'Thickness bounds are qualified; the requested tolerance is not reached.',
          )
    return r.reason === 'source-wall-clearance-unproven'
      ? label(
          'Нижняя граница не подтверждена. Проверьте выделенные грани и выбор противоположных сторон.',
          'The lower bound is unproven. Inspect highlighted faces and choose opposing sides.',
        )
      : label(
          'Допустимый участок материала не найден. Уточните выбор сторон; отсутствие тонких участков не подтверждено.',
          'No qualified material chord was found. Refine the side selection; absence of thin regions is unproven.',
        )
  })
  return { sourceWallFaces, sourceWallFaceUncertain, sourceWallFaceFill, sourceWallMeasurement, sourceWallMessage }
}
