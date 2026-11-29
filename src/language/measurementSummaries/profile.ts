import type { SummaryFormat } from './format'

export function profileAndGearSummary({
  operation,
  parsed,
  russian,
  unit,
  format,
  bounds,
  pair,
}: SummaryFormat): string[] | undefined {
  if (
    [
      'evaluate_input_point',
      'evaluate_input_tangents',
      'classify_input_tangent_join',
      'classify_input_vertex_join',
    ].includes(operation)
  ) {
    if (parsed?.refusal) return [String(parsed.refusal)]
    const exact = (p: { numerator: string; denominator: string }[]) =>
      p.map(v => v.numerator + '/' + v.denominator).join(', ')
    if (Array.isArray(parsed?.point)) return ['XYZ · ' + exact(parsed.point) + ' ' + unit]
    if (parsed?.join) {
      const labels: Record<string, string> = {
        Corner: 'Угол',
        Reversal: 'Разворот',
        OneSided: 'Односторонняя касательная',
        Stationary: 'Стационарная точка',
      }
      return [russian ? (labels[parsed.join] ?? String(parsed.join)) : String(parsed.join)]
    }
    if (parsed?.tangents) {
      const sides = [
        ['before', russian ? 'До стыка' : 'Before'],
        ['after', russian ? 'После стыка' : 'After'],
      ] as const
      return sides.flatMap(([key, label]) =>
        Array.isArray(parsed.tangents[key]) ? [label + ' · ' + exact(parsed.tangents[key])] : [],
      )
    }
    return [russian ? 'Параметр вне ребра' : 'Parameter outside edge']
  }
  if (
    [
      'lift_exact_periodic_surface_region_components',
      'build_exact_periodic_surface_trim_components',
      'build_exact_periodic_surface_trim_patches',
      'build_exact_periodic_surface_trim_edges',
    ].includes(operation)
  ) {
    if (parsed?.refusal) return [String(parsed.refusal)]
    return [(russian ? 'Компоненты · ' : 'Components · ') + parsed?.components?.length]
  }
  if (
    ['trimmed_surface_area_in_window', 'trimmed_surface_centroid', 'trimmed_surface_area_inertia'].includes(operation)
  ) {
    if (parsed?.refusal) return [String(parsed.refusal)]
    if (parsed?.centroidBoundsMm)
      return parsed.centroidBoundsMm.map((b: number[], i: number) => 'XYZ'[i] + ' · ' + b.join(' … ') + ' ' + unit)
    if (parsed?.inertiaBoundsMm4)
      return parsed.inertiaBoundsMm4.map(
        (row: number[][], i: number) => 'XYZ'[i] + ' · ' + row.map(b => b.join(' … ')).join(' / '),
      )
    return parsed?.measure?.area
      ? [parsed.measure.area.boundsMm2.join(' … ') + ' ' + unit + '²']
      : [russian ? 'Граница не получена' : 'Bound unavailable']
  }
  if (operation.startsWith('radial_cam_'))
    return [
      (russian ? 'Выборочная погрешность · ' : 'Sampled deviation · ') + format(parsed.maxSampledErrorMm) + ' ' + unit,
      (russian ? 'Участки · ' : 'Spans · ') + parsed.spans,
      ...(parsed.sampledUndercut ? [russian ? 'Обнаружено подрезание' : 'Sampled undercut detected'] : []),
    ]
  if (operation === 'rack_profile' || operation === 'brep_rack')
    return [
      (russian ? 'Шаг · ' : 'Pitch · ') + format(parsed.pitchMm) + ' ' + unit,
      (russian ? 'Ширина · ' : 'Width · ') + format(parsed.widthMm) + ' ' + unit,
    ]
  if (operation === 'finite_external_thread' || operation === 'finite_internal_thread')
    return [
      (russian ? 'Погрешность стенок ≤ ' : 'Wall deviation ≤ ') + format(parsed.patchErrorUpperMm) + ' ' + unit,
      (russian ? 'Осевое отклонение обрезки ≤ ' : 'Axial trim deviation ≤ ') +
        format(parsed.axialErrorBandUpperMm) +
        ' ' +
        unit,
    ]
  if (operation === 'finite_za_worm' || operation === 'finite_za_wheel')
    return [(russian ? 'Погрешность стенок ≤ ' : 'Wall deviation ≤ ') + format(parsed.wallErrorUpperMm) + ' ' + unit]
  if (operation === 'verified_bevel_gear')
    return [(russian ? 'Погрешность ≤ ' : 'Deviation ≤ ') + format(parsed.worldErrorUpperMm) + ' ' + unit]
  if (operation === 'brep_nurbs_gear_span' || operation === 'brep_nurbs_verified_gear') {
    const lines: string[] = []
    if (operation === 'brep_nurbs_verified_gear') {
      lines.push((russian ? 'Профиль ≤ ' : 'Profile ≤ ') + format(parsed.profileErrorUpperMm) + ' ' + unit)
      lines.push(
        (russian ? 'Боковая поверхность ≤ ' : 'Flank surface ≤ ') + format(parsed.idealWallErrorUpperMm) + ' ' + unit,
      )
    }
    if (Array.isArray(parsed.counts))
      lines.push((russian ? 'Охват в зубьях · ' : 'Measurable tooth counts · ') + parsed.counts.join(', '))
    if (pair(parsed.nominalWidthMm))
      lines.push((russian ? 'Общая нормаль · ' : 'Nominal span · ') + bounds(parsed.nominalWidthMm) + ' ' + unit)
    if (pair(parsed.inferredThinningMm))
      lines.push((russian ? 'Утонение зуба · ' : 'Tooth thinning · ') + bounds(parsed.inferredThinningMm) + ' ' + unit)
    return lines
  }
  return undefined
}
