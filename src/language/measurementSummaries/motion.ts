import type { SummaryFormat } from './format'

export function axisMotionSummary({ operation, parsed, russian, unit, format, bounds, pair }: SummaryFormat): string[] {
  if (operation.startsWith('curve_axis_motion_') && parsed) {
    const status = (key: unknown) =>
      key === 'within'
        ? russian
          ? 'В пределах лимита'
          : 'Within limit'
        : key === 'exceeds'
          ? russian
            ? 'Лимит превышен'
            : 'Limit exceeded'
          : russian
            ? 'Результат неопределён'
            : 'Undetermined'
    const lines: string[] = []
    if (Array.isArray(parsed.cells)) {
      const counts = { within: 0, exceeds: 0, undetermined: 0 }
      for (const cell of parsed.cells) {
        const states = Array.isArray(cell?.axisStatuses)
          ? cell.axisStatuses.flat()
          : Array.isArray(cell?.statuses)
            ? cell.statuses
            : [cell?.status]
        if (states.includes('exceeds')) counts.exceeds++
        else if (states.length && states.every((state: string) => state === 'within')) counts.within++
        else counts.undetermined++
      }
      lines.push(
        russian
          ? `Участки в пределах лимита: ${counts.within}, с превышением: ${counts.exceeds}, неопределённые: ${counts.undetermined}`
          : `Intervals within limit: ${counts.within}, exceeding: ${counts.exceeds}, unresolved: ${counts.undetermined}`,
      )
    }
    if (parsed.status) lines.push(status(parsed.status))
    for (const [key, label] of [
      ['speedBounds', russian ? 'Скорость' : 'Speed'],
      ['accelerationBounds', russian ? 'Ускорение' : 'Acceleration'],
      ['jerkBounds', russian ? 'Рывок' : 'Jerk'],
      ['slowdownBounds', russian ? 'Коэффициент замедления' : 'Slowdown factor'],
      ['durationBounds', russian ? 'Длительность в единицах параметра' : 'Duration in parameter units'],
    ] as const) {
      const endpoints = parsed[key]
      if (
        Array.isArray(endpoints) &&
        endpoints.length === 2 &&
        endpoints.every(x => Number.isFinite(x) || x === 'unbounded')
      ) {
        lines.push(label + ' · ' + endpoints.map(x => (x === 'unbounded' ? '∞' : format(x))).join(' … '))
      }
    }
    return lines
  }
  if (operation === 'curve_axial_derivative_peak') {
    if (!pair(parsed?.peakBounds) || ![1, 2, 3].includes(parsed.order)) return []
    const label = (russian ? ['Скорость', 'Ускорение', 'Рывок'] : ['Speed', 'Acceleration', 'Jerk'])[parsed.order - 1]
    const lines = [`${label} · ${bounds(parsed.peakBounds)} ${unit}/Δu^${parsed.order}`]
    if (Array.isArray(parsed.parameterIntervals)) {
      for (const interval of parsed.parameterIntervals) {
        if (pair(interval)) lines.push(`u ∈ [${interval.map(format).join(' … ')}]`)
      }
    }
    return lines
  }
  if (operation === 'curve_directional_travel_full' && pair(parsed?.totalBoundsMm))
    return [(russian ? 'Суммарный ход' : 'Total travel') + ' · ' + bounds(parsed.totalBoundsMm) + ' ' + unit]
  if (
    ![
      'curve_check_backtracking',
      'curve_directional_travel_signed',
      'curve_measure_directional_travel',
      'curve_measure_directional_travel_batch',
    ].includes(operation)
  )
    return []
  const rows = operation.endsWith('_batch') ? parsed?.intervals : [parsed]
  if (!Array.isArray(rows)) return []
  return rows.flatMap(row => {
    if (!pair(row?.parameterInterval) || !pair(row.forwardBoundsMm) || !pair(row.reverseBoundsMm)) return []
    const status =
      row.reverseStatus === 'within'
        ? russian
          ? 'в пределах лимита'
          : 'within limit'
        : row.reverseStatus === 'exceeds'
          ? russian
            ? 'лимит превышен'
            : 'limit exceeded'
          : row.reverseStatus === 'undetermined'
            ? russian
              ? 'сравнение с лимитом неопределённо'
              : 'limit comparison inconclusive'
            : ''
    return [
      `[${row.parameterInterval.map(format).join(' … ')}] · ${russian ? 'Вперёд' : 'Forward'} ${bounds(row.forwardBoundsMm)} ${unit} · ${russian ? 'Назад' : 'Reverse'} ${bounds(row.reverseBoundsMm)} ${unit}${status ? ' · ' + status : ''}`,
    ]
  })
}
