import type { SummaryFormat } from './format'

export function periodicSurfaceSummary({
  operation,
  parsed,
  russian,
  unit,
  format,
  bounds,
  pair,
}: SummaryFormat): string[] | undefined {
  if (
    operation.includes('periodic_surface_region') ||
    operation.includes('periodic_surface_contour_forest') ||
    operation.includes('periodic_surface_path')
  ) {
    if (parsed?.location) return [String(parsed.location)]
    if (Array.isArray(parsed?.locations)) return [parsed.locations.join(', ')]
    if (typeof parsed?.simple === 'boolean')
      return [
        russian
          ? parsed.simple
            ? 'Простой контур'
            : 'Контур с самоконтактом'
          : parsed.simple
            ? 'Simple contour'
            : 'Self-contacting contour',
      ]
    if (typeof parsed?.disjoint === 'boolean')
      return [
        russian
          ? parsed.disjoint
            ? 'Границы раздельны'
            : 'Границы соприкасаются'
          : parsed.disjoint
            ? 'Disjoint boundaries'
            : 'Boundary contact',
      ]
    if (parsed?.relation?.kind) return [parsed.relation.kind]
    if (Array.isArray(parsed?.nodes)) return [(russian ? 'Контуры · ' : 'Contours · ') + parsed.nodes.length]
    if (parsed?.area)
      return [(russian ? 'Площадь UV · ' : 'UV area · ') + parsed.area.numerator + '/' + parsed.area.denominator]
    if (Array.isArray(parsed?.components))
      return [(russian ? 'Компоненты · ' : 'Components · ') + parsed.components.length]
    if (parsed?.refusal) return [String(parsed.refusal)]
  }
  if (operation.includes('periodic_surface_path') || operation.includes('wrapped_surface_point')) {
    if (parsed?.refusal) return [String(parsed.refusal)]
    if (parsed?.signedArea)
      return [
        (russian ? 'Ориентированная площадь UV' : 'Signed UV area') +
          ' · ' +
          parsed.signedArea.numerator +
          '/' +
          parsed.signedArea.denominator,
      ]
    if (pair(parsed?.winding)) return [(russian ? 'Обороты U, V' : 'U, V winding') + ' · ' + parsed.winding.join(', ')]
    if (Array.isArray(parsed?.point)) return ['XYZ · ' + parsed.point.map(format).join(', ') + ' ' + unit]
    const entries = parsed?.samples ?? parsed?.parameters
    return Array.isArray(entries) ? [(russian ? 'Число точек · ' : 'Points · ') + entries.length] : []
  }
  if (
    operation.includes('input_contour') ||
    operation.includes('input_segment') ||
    operation.includes('input_patch_max')
  ) {
    if (parsed?.buildRefused || parsed?.refusal)
      return [russian ? 'Построение или измерение не подтверждено' : 'Construction or measurement unresolved']
    if (pair(parsed?.length?.boundsMm))
      return [(russian ? 'Длина · ' : 'Length · ') + bounds(parsed.length.boundsMm) + ' ' + unit]
    if (pair(parsed?.parameterBounds)) return ['u ∈ [' + parsed.parameterBounds.map(format).join(' … ') + ']']
    if (Array.isArray(parsed?.stations)) return [(russian ? 'Число точек · ' : 'Stations · ') + parsed.stations.length]
    if (Array.isArray(parsed?.vertexPrefixBoundsMm))
      return [(russian ? 'Число вершин · ' : 'Vertices · ') + parsed.vertexPrefixBoundsMm.length]
    if (pair(parsed?.maximumBoundsMm2))
      return [
        (russian ? 'Максимальная проекция · ' : 'Maximum projection · ') +
          bounds(parsed.maximumBoundsMm2) +
          ' ' +
          unit +
          '²',
      ]
    if (Array.isArray(parsed?.exactAreaVector))
      return parsed.exactAreaVector.map(
        (q: { numerator: string; denominator: string }, i: number) =>
          ['X', 'Y', 'Z'][i] + ' · ' + q.numerator + '/' + q.denominator + ' ' + unit + '²',
      )
    if (Array.isArray(parsed?.areaVectorBoundsMm2))
      return parsed.areaVectorBoundsMm2
        .filter(pair)
        .map((v: number[], i: number) => ['X', 'Y', 'Z'][i] + ' · ' + bounds(v) + ' ' + unit + '²')
    return [russian ? 'Результат неопределён' : 'Result unresolved']
  }
  if (
    [
      'locate_input_parameter',
      'locate_edge_parameter',
      'locate_input_range',
      'extract_input_range_curves',
      'extract_input_range_curve_pairs',
    ].includes(operation)
  ) {
    if (parsed?.refusal) return [String(parsed.refusal)]
    if (Array.isArray(parsed?.result)) return [String(parsed.result.length) + (russian ? ' участков' : ' pieces')]
    return parsed?.result
      ? [String(parsed.result.contour) + ' / ' + String(parsed.result.segment)]
      : [russian ? 'Ребро не найдено' : 'Edge not found']
  }
  return undefined
}

export function trimmedSurfaceSummary({
  operation,
  parsed,
  russian,
  unit,
  format,
  bounds,
  pair,
}: SummaryFormat): string[] | undefined {
  if (operation === 'surface_trim_range_length')
    return pair(parsed?.length?.boundsMm)
      ? [(russian ? 'Длина · ' : 'Length · ') + bounds(parsed.length.boundsMm) + ' ' + unit]
      : [russian ? 'Длина неопределённа' : 'Length unresolved']
  if (operation.startsWith('surface_trim_sheet')) {
    if (Array.isArray(parsed?.edgeBindings))
      return [(russian ? 'Привязки рёбер · ' : 'Edge bindings · ') + parsed.edgeBindings.length]
    return [russian ? 'Оболочка построена' : 'Sheet constructed']
  }
  if (operation.startsWith('surface_trim_contour_')) {
    if (Array.isArray(parsed?.joins)) return [(russian ? 'Число стыков · ' : 'Joins · ') + parsed.joins.length]
    if (Array.isArray(parsed?.stations))
      return [(russian ? 'Число точек деления · ' : 'Division points · ') + parsed.stations.length]
    if (pair(parsed?.parameterBounds)) return ['u ∈ [' + parsed.parameterBounds.map(format).join(' … ') + ']']
    return [String(parsed?.refusalStage ?? parsed?.status ?? '')]
  }
  if (
    operation === 'surface_trim_patch_area_vector' &&
    Array.isArray(parsed?.boundsMm2) &&
    parsed.boundsMm2.every(pair)
  ) {
    return parsed.boundsMm2.map((v: number[], i: number) => ['X', 'Y', 'Z'][i] + ' · ' + bounds(v) + ' ' + unit + '²')
  }
  if (operation.startsWith('surface_trim_')) {
    return pair(parsed?.boundsMm2)
      ? [(russian ? 'Площадь · ' : 'Area · ') + bounds(parsed.boundsMm2) + ' ' + unit + '²']
      : [russian ? 'Площадь неопределённа' : 'Area unresolved']
  }
  if (operation === 'surface_measure_trimmed_mass') {
    if (!pair(parsed?.massBoundsKg))
      return [
        russian
          ? 'Масса не определена при заданных допусках и бюджете'
          : 'Mass unresolved under the requested tolerances and budget',
      ]
    const status = parsed.twoPlaneBalance?.status ?? parsed.axisBalance?.status
    const verdict =
      status === 'within'
        ? russian
          ? 'Балансировка в допуске'
          : 'Balance within tolerance'
        : status === 'outside'
          ? russian
            ? 'Дисбаланс превышает допуск'
            : 'Unbalance exceeds tolerance'
          : status === 'undetermined'
            ? russian
              ? 'Балансировка неопределённа'
              : 'Balance undetermined'
            : ''
    const axisLines: string[] = []
    if (Array.isArray(parsed.principalAxes)) {
      parsed.principalAxes.forEach(
        (
          axis: { direction: number[]; distanceBoundsMm?: number[]; angleSineBounds?: number[] } | null,
          index: number,
        ) => {
          if (
            !axis ||
            !Array.isArray(axis.direction) ||
            axis.direction.length !== 3 ||
            !axis.direction.every(Number.isFinite)
          )
            return
          const label = (russian ? 'Главная ось ' : 'Principal axis ') + (index + 1)
          axisLines.push(label + ' · [' + axis.direction.map(format).join(', ') + ']')
          if (pair(axis.distanceBoundsMm))
            axisLines.push((russian ? 'Расстояние · ' : 'Distance · ') + bounds(axis.distanceBoundsMm) + ' ' + unit)
          if (pair(axis.angleSineBounds)) axisLines.push('sin θ · ' + bounds(axis.angleSineBounds))
        },
      )
    }
    return [
      ...axisLines,
      ...(verdict ? [verdict] : []),
      (russian ? 'Общая масса · ' : 'Total mass · ') + bounds(parsed.massBoundsKg) + (russian ? ' кг' : ' kg'),
    ]
  }
  return undefined
}
