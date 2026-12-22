import { callGeometryRust } from '../../../kernel/geometry/kernel'
import type { Value } from '../../rushGraphNurbsKernel'
import type { NurbsCurve } from '../../../kernel/nurbsCurve'
import type { NurbsSurface } from '../../../kernel/nurbsSurface'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Distances, lengths and directional travel along curves and surfaces. */
export function buildDistanceAndTravelQuery(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'curve_axis_motion_partition_speed':
    case 'curve_axis_motion_partition_motion':
    case 'curve_axis_motion_partition_axes':
    case 'curve_axis_motion_limits':
    case 'curve_axis_motion_slowdown':
    case 'curve_axis_motion_multi_slowdown':
    case 'curve_axis_motion_duration':
    case 'curve_axis_motion_deadline': {
      const curve = needCurve(n.input)
      const mode = n.op.slice('curve_axis_motion_'.length)
      const report = callGeometryRust<object>('nurbs_curve_axis_motion', {
        curve,
        mode: mode === 'multi_slowdown' ? 'multiSlowdown' : mode,
        parameterInterval: n.interval,
        directions: 'axis_vector' in n ? [n.axis_vector] : n.directions,
        limits: 'speed_limit' in n ? [[n.speed_limit, 0, 0]] : n.limits,
        ...('parameter_tolerance' in n ? { parameterTolerance: n.parameter_tolerance } : { tolerances: n.tolerances }),
        maxCells: n.max_cells,
        ...('deadline' in n ? { deadline: n.deadline } : {}),
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'curve_directional_travel_full':
    case 'curve_directional_travel_signed':
    case 'curve_check_backtracking': {
      const curve = needCurve(n.input)
      const report = callGeometryRust<object>('nurbs_' + n.op, {
        curve,
        direction: n.axis_vector,
        toleranceMm: n.tolerance_mm,
        maxCells: n.max_cells,
        ...(n.op === 'curve_check_backtracking'
          ? { parameterInterval: n.interval, reverseLimitMm: n.reverse_limit }
          : {}),
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'curve_nearest_point':
    case 'surface_nearest_point':
    case 'curve_pair_distance':
    case 'curve_surface_distance':
    case 'surface_pair_distance': {
      const surfaceInput = n.op === 'surface_nearest_point' || n.op === 'surface_pair_distance'
      const source = surfaceInput
        ? { kind: 'surface' as const, data: needSurface(n.input) }
        : { kind: 'curve' as const, data: needCurve(n.input) }
      const options = { toleranceMm: n.tolerance_mm, maxCells: n.max_cells }
      const report =
        'probe_point' in n
          ? callGeometryRust<object>(n.op, { geometry: source.data, point: n.probe_point, ...options })
          : callGeometryRust<object>(
              n.op === 'curve_pair_distance'
                ? 'curve_distance'
                : n.op === 'surface_pair_distance'
                  ? 'surface_distance'
                  : n.op,
              {
                a: source.data,
                b: n.op === 'curve_pair_distance' ? needCurve(n.target_geometry) : needSurface(n.target_geometry),
                ...options,
              },
            )
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = source
      break
    }
    case 'surface_area_bounds': {
      const surface = needSurface(n.input)
      const report = callGeometryRust<object>(n.op, {
        surface,
        tolerance_mm2: n.tolerance_mm2,
        max_cells: n.max_cells,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'curve_length_bounds':
    case 'curve_station_at_length':
    case 'curve_divide_by_length': {
      const { id: _id, op, input, ...options } = n
      const curve = needCurve(input)
      const report = callGeometryRust<object>(op, { curve, ...options })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'curve_measure_directional_travel':
    case 'curve_measure_directional_travel_batch': {
      const curve = needCurve(n.input)
      const batch = n.op === 'curve_measure_directional_travel_batch'
      const report = callGeometryRust<object>(
        batch ? 'nurbs_measure_curve_directional_travel_batch' : 'nurbs_measure_curve_directional_travel',
        {
          curve,
          direction: n.axis_vector,
          maxCells: n.max_cells,
          toleranceMm: n.tolerance_mm,
          ...(batch ? { parameterIntervals: n.intervals } : { parameterInterval: n.interval }),
          ...(n.reverse_limit === undefined ? {} : { reverseLimitMm: n.reverse_limit }),
        },
      )
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Trim contours and paths on periodic surfaces. */
export function buildPeriodicTrimQuery(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'surface_trim_contour_audit':
    case 'surface_trim_contour_station':
    case 'surface_trim_contour_station_box':
    case 'surface_trim_contour_divide':
    case 'surface_trim_patch_area_vector':
    case 'surface_trim_patch_projected_area': {
      const surface = needSurface(n.input)
      const operation = {
        surface_trim_contour_audit: 'brep_audit_exact_periodic_trim_contour',
        surface_trim_contour_station: 'brep_locate_exact_periodic_trim_contour_station',
        surface_trim_contour_station_box: 'brep_enclose_exact_periodic_trim_contour_station',
        surface_trim_contour_divide: 'brep_divide_exact_periodic_trim_contour_by_length',
        surface_trim_patch_area_vector: 'brep_bound_exact_periodic_trim_patch_area',
        surface_trim_patch_projected_area: 'brep_bound_exact_periodic_trim_directional_area',
      }[n.op]
      const report = callGeometryRust<object>(operation, {
        surface,
        contours: n.contours,
        maxWork: n.max_work,
        ...('contour' in n ? { contour: n.contour } : {}),
        ...('outer_contour' in n ? { outerContour: n.outer_contour } : {}),
        ...('distance_mm' in n ? { distanceMm: n.distance_mm } : {}),
        ...('divisions' in n ? { divisions: n.divisions } : {}),
        ...('tolerance_mm' in n ? { toleranceMm: n.tolerance_mm } : {}),
        ...('parameter_tolerance' in n ? { parameterTolerance: n.parameter_tolerance } : {}),
        ...('max_cells' in n ? { maxCells: n.max_cells } : {}),
        ...('tolerance_mm2' in n ? { toleranceMm2: n.tolerance_mm2 } : {}),
        ...('normal' in n ? { normal: n.normal } : {}),
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'surface_trim_range_length': {
      const surface = needSurface(n.input)
      const range = [n.range_start, n.range_end].map(pair => {
        const [numerator, denominator] = pair.split('/')
        return { numerator, denominator }
      })
      const report = callGeometryRust<object>('brep_measure_exact_periodic_trim_range', {
        surface,
        contours: n.contours,
        contour: n.contour,
        segment: n.segment,
        range,
        toleranceMm: n.tolerance_mm,
        maxWork: n.max_work,
        maxCells: n.max_cells,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'evaluate_exact_wrapped_surface_point':
    case 'evaluate_exact_wrapped_surface_points':
    case 'lift_exact_periodic_surface_path':
    case 'exact_periodic_surface_path_winding':
    case 'exact_periodic_surface_path_signed_area':
    case 'exact_periodic_surface_path_centroid':
    case 'exact_periodic_surface_path_inertia': {
      const surface = needSurface(n.input)
      const report = callGeometryRust<object>(n.op, {
        surface,
        max_work: n.max_work,
        ...('uv' in n ? { uv: n.uv } : { parameters: n.uv_points }),
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'classify_exact_periodic_surface_path_point':
    case 'classify_exact_periodic_surface_path_points':
    case 'classify_exact_periodic_surface_region_points':
    case 'certify_exact_periodic_surface_path_simplicity':
    case 'check_exact_periodic_surface_path_contact':
    case 'relate_exact_periodic_surface_paths':
    case 'exact_periodic_surface_contour_forest':
    case 'exact_periodic_surface_region_area':
    case 'exact_periodic_surface_region_component_centroids':
    case 'exact_periodic_surface_region_component_inertia': {
      const { id: _id, op, input, ...parameters } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { surface, ...parameters })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Highlight lines, continuity checks and derivative fields. */
export function buildFieldAnalysis(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'surface_highlight_lines':
    case 'surface_reflection_lines':
    case 'surface_isophote_analysis':
    case 'surface_dent_detection': {
      const { id: _id, input, op, ...options } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { surface, ...options })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'surface_trace_agreement': {
      const { id: _id, input, inputs, op, ...settings } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, {
        surface,
        curve: needCurve(inputs[0]),
        pcurve: needCurve(inputs[1]),
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'curve_axial_derivative_peak': {
      const curve = needCurve(n.input)
      const report = callGeometryRust<object>('nurbs_measure_curve_axial_derivative_peak', {
        curve,
        direction: n.axis_vector,
        parameterInterval: n.interval,
        order: n.order,
        tolerance: n.tolerance_mm,
        maxCells: n.max_cells,
        ...(n.parameter_tolerance === undefined ? {} : { parameterTolerance: n.parameter_tolerance }),
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'surface_edit_deviation':
    case 'surface_seam_g0':
    case 'surface_seam_g1':
    case 'surface_seam_g2': {
      const { id: _id, op, input, target_geometry, ...options } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { surface, target: needSurface(target_geometry), ...options })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'curve_edit_deviation':
    case 'curve_join_continuity': {
      const { id: _id, op, input, target_geometry, ...options } = n
      const curve = needCurve(input)
      const report = callGeometryRust<object>(op, { curve, target: needCurve(target_geometry), ...options })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'curve_self_contacts': {
      const { id: _id, op, input, ...options } = n
      const curve = needCurve(input)
      const report = callGeometryRust<object>(op, { curve, ...options })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'bounded_surface_partial_field':
    case 'surface_partial_field':
    case 'bounded_surface_area_normal_field':
    case 'surface_area_normal_field':
    case 'bounded_surface_gaussian_field':
    case 'bounded_surface_mean_squared_field':
    case 'bounded_surface_principal_gap_squared_field':
    case 'bounded_surface_metric_field':
    case 'surface_gaussian_field':
    case 'surface_mean_squared_field':
    case 'surface_principal_gap_squared_field':
    case 'surface_metric_field':
    case 'bounded_surface_mixed_partial_field':
    case 'surface_mixed_partial_field': {
      const { id: _id, op, input, return_field, ...settings } = n
      const source = needSurface(input)
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface; patchCount: number }>(op, {
        source,
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: return_field ? surface : source }
      break
    }
    case 'bounded_curve_derivative_field':
    case 'curve_derivative_field':
    case 'bounded_curve_torsion_field':
    case 'bounded_curve_speed_squared_field':
    case 'curve_torsion_field':
    case 'curve_speed_squared_field':
    case 'bounded_curve_binormal_field':
    case 'curve_binormal_field':
    case 'bounded_curve_curvature_squared_field':
    case 'curve_curvature_squared_field': {
      const { id: _id, op, input, return_field, ...settings } = n
      const source = needCurve(input)
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; spanCount: number }>(op, {
        source,
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: return_field ? curve : source }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Bounds, contacts, crossings and curvature of the input geometry. */
export function buildGeometryQuery(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { get, needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'affine_control_support': {
      const source = get(n.input)
      if (source.kind !== 'curve' && source.kind !== 'surface')
        throw new Error('Affine support needs a curve or surface')
      const report = callGeometryRust<object>(n.op, { [source.kind]: source.data, max_work: n.max_work })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = source
      break
    }
    case 'signed_shell_volume': {
      const { input, inputs, id: _id, op, ...settings } = n
      const surfaces = [input, ...inputs].map(ref => needSurface(ref))
      const report = callGeometryRust<object>(op, { surfaces, ...settings })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surfaces[0]! }
      break
    }
    case 'geometry_bounds_union':
    case 'geometry_conditioning':
    case 'coordinate_frame_local':
    case 'coordinate_frame_world': {
      const source = get(n.input)
      if (source.kind !== 'curve' && source.kind !== 'surface') throw new Error('Expected a curve or surface')
      if (n.op === 'geometry_bounds_union') {
        const items = [n.input, ...n.inputs].map(ref => {
          const geometry = get(ref)
          if (geometry.kind !== 'curve' && geometry.kind !== 'surface')
            throw new Error('Bounds require curves or surfaces')
          return { [geometry.kind]: geometry.data }
        })
        const report = callGeometryRust<object>(n.op, { items })
        constructionReports[key] = { measurement: { operation: n.op, report } }
        result = source
      } else if (n.op === 'geometry_conditioning') {
        const report = callGeometryRust<object>(n.op, { [source.kind]: source.data })
        constructionReports[key] = { measurement: { operation: n.op, report } }
        result = source
      } else {
        const frame = { origin: n.origin, frame_scale: n.frame_scale }
        result =
          source.kind === 'curve'
            ? { kind: 'curve', data: callGeometryRust<NurbsCurve>(n.op, { curve: source.data, ...frame }) }
            : { kind: 'surface', data: callGeometryRust<NurbsSurface>(n.op, { surface: source.data, ...frame }) }
      }
      break
    }
    case 'surface_self_contacts':
    case 'surface_span_regularity': {
      const surface = needSurface(n.input)
      const report =
        n.op === 'surface_self_contacts'
          ? callGeometryRust<object>('nurbs_surface_self_intersection_audit', { surface, maxSpans: n.max_spans })
          : callGeometryRust<object>(n.op, { surface, max_cells: n.max_cells })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'surface_ray_hits': {
      const { id: _id, op, input, ...parameters } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { surface, ...parameters })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'curve_plane_roots':
    case 'curve_pair_crossings':
    case 'curve_plane_chart_crossings': {
      const curve = needCurve(n.input)
      const parameters =
        n.op === 'curve_plane_roots'
          ? {
              plane_normal: n.plane_normal,
              plane_offset_mm: n.plane_offset_mm,
              parameter_tolerance: n.parameter_tolerance,
            }
          : {
              target: n.op === 'curve_pair_crossings' ? needCurve(n.target_geometry) : needSurface(n.target_geometry),
              tolerance_mm: n.tolerance_mm,
            }
      const report = callGeometryRust<object>(n.op, { curve, ...parameters, max_cells: n.max_cells })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'curve_curvature_torsion': {
      const curve = needCurve(n.input)
      const report = callGeometryRust<object>(n.op, {
        curve,
        parameter: n.parameter,
        query_side: n.query_side ?? 'automatic',
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'surface_principal_curvatures': {
      const surface = needSurface(n.input)
      const report = callGeometryRust<object>(n.op, {
        surface,
        uv: n.uv,
        u_side: n.u_side ?? 'automatic',
        v_side: n.v_side ?? 'automatic',
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    default:
      return undefined
  }
  return result
}
