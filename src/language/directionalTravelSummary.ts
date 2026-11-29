import { summaryFormat } from './measurementSummaries/format'
import { periodicSurfaceSummary, trimmedSurfaceSummary } from './measurementSummaries/surface'
import { profileAndGearSummary } from './measurementSummaries/profile'
import { axisMotionSummary } from './measurementSummaries/motion'
import { surfaceAndSolidLabels } from './measurementLabels/surfaceAndSolid'
import { motionAndClearanceLabels } from './measurementLabels/motionAndClearance'
import { toolpathAndProfileLabels } from './measurementLabels/toolpathAndProfile'

export function curveMeasurementLabel(operation: string, russian: boolean): string {
  if (operation === 'export_iges_body') return russian ? 'Экспорт тела IGES' : 'IGES body export'
  if (operation === 'open_iges_file' || operation === 'reopen_iges_body')
    return russian ? 'Импорт тела IGES' : 'IGES body import'
  if (operation === 'open_iges_curve') return russian ? 'Кривая IGES' : 'IGES curve'
  if (operation === 'open_iges_surface') return russian ? 'Поверхность IGES' : 'IGES surface'
  if (
    [
      'lift_exact_periodic_surface_region_components',
      'build_exact_periodic_surface_trim_components',
      'build_exact_periodic_surface_trim_patches',
      'build_exact_periodic_surface_trim_edges',
    ].includes(operation)
  )
    return russian ? 'Компоненты обрезки' : 'Trim components'
  if (
    operation.includes('periodic_surface_region') ||
    operation.includes('periodic_surface_contour_forest') ||
    operation.includes('periodic_surface_paths')
  )
    return russian ? 'Область на периодической поверхности' : 'Periodic chart region'
  if (operation.includes('periodic_surface_path') || operation.includes('wrapped_surface_point'))
    return russian ? 'Измерение в периодических координатах' : 'Periodic chart measurement'
  if (
    operation.includes('input_contour') ||
    operation.includes('input_segment') ||
    operation.includes('input_patch_max')
  ) {
    if (operation.includes('project')) return russian ? 'Проекция контура' : 'Contour projection'
    return russian ? 'Длина и положение вдоль контура' : 'Distance and position along contour'
  }
  if (
    [
      'locate_input_parameter',
      'locate_edge_parameter',
      'locate_input_range',
      'extract_input_range_curves',
      'extract_input_range_curve_pairs',
    ].includes(operation)
  )
    return russian ? 'Привязка ребра' : 'Edge binding'
  if (
    [
      'evaluate_input_point',
      'evaluate_input_tangents',
      'classify_input_tangent_join',
      'classify_input_vertex_join',
    ].includes(operation)
  )
    return russian ? 'Геометрия ребра' : 'Edge geometry'
  if (Object.hasOwn(surfaceAndSolidLabels, operation)) return surfaceAndSolidLabels[operation]![russian ? 0 : 1]
  if (['surface_seam_g0', 'surface_seam_g1', 'surface_seam_g2'].includes(operation))
    return (russian ? 'Сопряжение поверхностей ' : 'Surface seam ') + operation.slice(-2).toUpperCase()
  if (Object.hasOwn(motionAndClearanceLabels, operation)) return motionAndClearanceLabels[operation]![russian ? 0 : 1]
  if (operation.startsWith('radial_cam_')) return russian ? 'Профиль кулачка' : 'Cam profile'
  if (operation === 'rack_profile' || operation === 'brep_rack') return russian ? 'Зубчатая рейка' : 'Gear rack'
  if (Object.hasOwn(toolpathAndProfileLabels, operation)) return toolpathAndProfileLabels[operation]![russian ? 0 : 1]
  if (operation.startsWith('surface_trim_sheet')) return russian ? 'Обрезанная оболочка' : 'Trimmed sheet'
  if (operation.startsWith('surface_trim_contour_')) return russian ? 'Измерение контура' : 'Contour measurement'
  if (operation === 'surface_trim_patch_area_vector') return russian ? 'Вектор площади' : 'Area vector'
  if (operation === 'surface_trim_patch_projected_area') return russian ? 'Площадь проекции' : 'Projected area'
  if (operation.startsWith('surface_trim_'))
    return russian ? 'Свойства обрезанной поверхности' : 'Trimmed surface properties'
  if (operation === 'surface_measure_trimmed_mass')
    return russian ? 'Масса обрезанных участков' : 'Trimmed surface mass'
  const motionLabels: Record<string, [string, string]> = {
    curve_axis_motion_partition_speed: ['Участки по лимиту скорости', 'Speed limit intervals'],
    curve_axis_motion_partition_motion: ['Участки по ограничениям движения', 'Motion limit intervals'],
    curve_axis_motion_partition_axes: ['Участки по нескольким осям', 'Multi-axis limit intervals'],
    curve_axis_motion_limits: ['Ограничения движения', 'Motion limits'],
    curve_axis_motion_slowdown: ['Замедление по оси', 'Axis slowdown'],
    curve_axis_motion_multi_slowdown: ['Замедление по нескольким осям', 'Multi-axis slowdown'],
    curve_axis_motion_duration: ['Длительность прохода', 'Traversal duration'],
    curve_axis_motion_deadline: ['Проверка срока прохода', 'Traversal deadline'],
  }
  if (Object.hasOwn(motionLabels, operation)) return motionLabels[operation]![russian ? 0 : 1]
  if (operation === 'curve_axial_derivative_peak') return russian ? 'Пик осевой производной' : 'Peak axial derivative'
  return russian ? 'Ход вдоль оси' : 'Travel along axis'
}

/** Present native bounds without rounding a small unresolved interval to zero. */
export function directionalTravelSummary(operation: string, report: string, russian: boolean): string[] {
  let parsed
  try {
    parsed = JSON.parse(report)
  } catch {
    return []
  }
  const context = summaryFormat(operation, parsed, russian)
  return (
    periodicSurfaceSummary(context) ??
    profileAndGearSummary(context) ??
    trimmedSurfaceSummary(context) ??
    axisMotionSummary(context)
  )
}
