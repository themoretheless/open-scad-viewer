import { callGeometryRust } from '../../../kernel/geometry/kernel'
import type { Value } from '../../rushGraphNurbsKernel'
import { tessellateNurbsBrep } from '../../../kernel/geometry/brep'
import type { NurbsBrep } from '../../../kernel/geometry/brep'
import type { NurbsCurve } from '../../../kernel/nurbsCurve'
import type { NurbsSurface } from '../../../kernel/nurbsSurface'
import { normalizePolygonMesh } from '../../../kernel/geometry/polygon'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Trim loops, input ranges and trimmed sheets. */
export function buildTrimInput(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'uv_loop_closure':
    case 'uv_loop_simplicity':
    case 'uv_trim_location': {
      const { id: _id, input, op, loops, ...options } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { loops: loops.map(loop => loop.map(needCurve)), ...options })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'extract_input_range_curves':
    case 'extract_input_range_curve_pairs': {
      const { id: _id, op, input, piece, ...args } = n
      const surface = needSurface(input)
      const usePcurve = 'use_pcurve' in args && args.use_pcurve
      if (usePcurve && piece === undefined) throw new Error('Selecting a face-local curve requires a piece index.')
      const report = callGeometryRust<{
        result: { curve: NurbsCurve; pcurve?: NurbsCurve }[] | null
        refusal: string | null
      }>(op, { surface, ...args })
      constructionReports[key] = { measurement: { operation: op, report } }
      if (piece === undefined) {
        result = { kind: 'surface', data: surface }
      } else {
        const selected = report.result?.[piece]
        const curve = usePcurve ? selected?.pcurve : selected?.curve
        if (!curve) throw new Error(report.refusal ?? 'Trim curve piece index is outside the extracted range.')
        result = { kind: 'curve', data: curve }
      }
      break
    }
    case 'locate_input_parameter':
    case 'locate_edge_parameter':
    case 'locate_input_range':
    case 'evaluate_input_point':
    case 'evaluate_input_tangents':
    case 'classify_input_tangent_join':
    case 'classify_input_vertex_join':
    case 'lift_exact_periodic_surface_region_components':
    case 'build_exact_periodic_surface_trim_components':
    case 'build_exact_periodic_surface_trim_patches':
    case 'build_exact_periodic_surface_trim_edges':
    case 'measure_input_contour_length':
    case 'measure_input_segment_length':
    case 'measure_input_segment_range_length':
    case 'locate_input_segment_at_length':
    case 'measure_input_contour_prefix_lengths':
    case 'locate_input_contour_at_lengths':
    case 'divide_input_contour_by_length':
    case 'exact_input_contour_projected_area':
    case 'exact_input_contour_polynomial_projected_area':
    case 'bound_input_contour_projected_area':
    case 'bound_input_patch_max_projected_area':
    case 'bound_input_patch_max_projection_direction': {
      const { id: _id, op, input, ...parameters } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { surface, ...parameters })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'surface_trim_sheet_display':
    case 'surface_trim_sheet_step': {
      const { id: _id, input, op, ...args } = n
      const delivery = callGeometryRust<{
        model: NurbsBrep | null
        step: string | null
        mesh: ReturnType<typeof tessellateNurbsBrep> | null
        refusal: string | null
        workUsed: number
      }>(op, { surface: needSurface(input), ...args })
      if (!delivery.model) throw new Error('Periodic sheet delivery refused: ' + delivery.refusal)
      constructionReports[key] = {
        measurement: { operation: op, report: { workUsed: delivery.workUsed, refusal: delivery.refusal } },
      }
      if (n.op === 'surface_trim_sheet_step') {
        if (!delivery.step) throw new Error('Missing periodic sheet STEP output')
        result = { kind: 'brep', data: delivery.model, stepText: delivery.step }
      } else {
        if (!delivery.mesh) throw new Error('Missing periodic sheet display mesh')
        result = {
          kind: 'brep',
          data: delivery.model,
          displayMesh: { segments: n.segments, mesh: normalizePolygonMesh(delivery.mesh) },
        }
      }
      break
    }
    case 'surface_trim_sheet':
    case 'surface_trim_sheet_edge_bindings':
    case 'surface_trim_sheet_input_bindings': {
      const operation = {
        surface_trim_sheet: 'brep_build_exact_periodic_trim_sheet',
        surface_trim_sheet_edge_bindings: 'brep_build_exact_periodic_trim_sheet_with_bindings',
        surface_trim_sheet_input_bindings: 'brep_build_exact_periodic_trim_sheet_with_input_bindings',
      }[n.op]
      const { model, ...report } = callGeometryRust<{
        model: NurbsBrep | null
        workUsed: number
        refusalStage: string | null
        edgeBindings?: unknown[]
      }>(operation, {
        surface: needSurface(n.input),
        contours: n.contours,
        toleranceMm: n.tolerance_mm,
        maxWork: n.max_work,
      })
      if (!model)
        throw new Error(
          'Trimmed sheet construction refused at ' + report.refusalStage + ' after ' + report.workUsed + ' work units.',
        )
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Areas, centroids and inertia of trimmed surfaces. */
export function buildTrimMeasure(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'combine_surface_measures':
    case 'combine_surface_densities': {
      const { id: _id, input, inputs, op, ...parameters } = n
      const surfaces = [input, ...inputs].map(id => needSurface(id))
      const report = callGeometryRust<object>(op, { surfaces, ...parameters })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surfaces[0]! }
      break
    }
    case 'mass_weighted_centroid':
    case 'physical_principal_moments':
    case 'physical_moment_gaps':
    case 'find_principal_axis':
    case 'bound_axis_projector':
    case 'certify_principal_direction':
    case 'tensor_principal_bounds':
    case 'tensor_axis_bounds':
    case 'trim_set_axis_bounds':
    case 'periodic_trim_set_area':
    case 'periodic_trim_set_centroid': {
      const { id: _id, input, op, ...parameters } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { surface, ...parameters })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'trimmed_surface_area_in_window':
    case 'trimmed_surface_centroid':
    case 'trimmed_surface_area_inertia': {
      const { id: _id, input, op, loops, ...args } = n
      const surface = needSurface(input)
      if (loops && (args.outer_contour !== undefined || args.max_work !== undefined))
        throw new Error('Outer contour and construction budget apply only to periodic contour construction.')
      const report = callGeometryRust<object>(op, {
        surface,
        ...args,
        ...(loops ? { loops: loops.map(loop => loop.map(needCurve)) } : {}),
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'surface_trim_area':
    case 'surface_trim_mass_properties':
    case 'surface_trim_window_properties':
    case 'surface_trim_set_properties': {
      const surface = needSurface(n.input)
      if (n.op === 'surface_trim_set_properties' && !!n.axis_point !== !!n.axis_vector) {
        throw new Error('The inertia axis needs both its point and direction.')
      }
      const operation = {
        surface_trim_area: 'brep_measure_exact_periodic_trim_surface_area',
        surface_trim_mass_properties: 'brep_measure_exact_periodic_trim_surface_mass_properties',
        surface_trim_window_properties: 'brep_measure_exact_periodic_trim_window_mass_properties',
        surface_trim_set_properties: 'brep_measure_exact_periodic_trim_patch_set_mass_properties',
      }[n.op]
      const report = callGeometryRust<object>(operation, {
        surface,
        contours: n.contours,
        toleranceMm2: n.tolerance_mm2,
        toleranceUv: n.tolerance_uv,
        maxWork: n.max_work,
        maxSurfaceCells: n.max_surface_cells,
        maxTrimCells: n.max_trim_cells,
        ...('outer_contour' in n ? { outerContour: n.outer_contour } : {}),
        ...('uv_window' in n ? { uvWindow: n.uv_window } : {}),
        ...('moment_tolerance' in n ? { momentToleranceMm4: n.moment_tolerance } : {}),
        ...('axis_point' in n && n.axis_point
          ? { inertiaAxis: { pointMm: n.axis_point, direction: n.axis_vector } }
          : {}),
        ...('reference_point' in n ? { inertiaReferencePointMm: n.reference_point } : {}),
        ...('radius_of_gyration' in n ? { includeAxisRadiusOfGyration: n.radius_of_gyration } : {}),
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'surface_measure_trimmed_mass': {
      const surface = needSurface(n.input)
      if (!!n.plane_point !== !!n.plane_normal || !!n.axis_point !== !!n.axis_vector) {
        throw new Error('A measurement plane or axis needs both its point and its direction.')
      }
      const report = callGeometryRust<object>('brep_measure_exact_periodic_trim_patch_set_density', {
        ...(n.principal_axes === undefined ? {} : { includePrincipalAxes: n.principal_axes }),
        ...(n.probe_point ? { principalAxisProbePointMm: n.probe_point } : {}),
        ...(n.probe_direction ? { principalAxisProbeDirection: n.probe_direction } : {}),
        ...(n.balance_tolerance === undefined ? {} : { axisBalanceToleranceMm: n.balance_tolerance }),
        ...(n.static_unbalance === undefined ? {} : { includeStaticUnbalance: n.static_unbalance }),
        ...(n.couple_unbalance === undefined ? {} : { includeCoupleUnbalance: n.couple_unbalance }),
        ...(n.plane_offsets ? { balancePlaneOffsetsMm: n.plane_offsets } : {}),
        ...(n.plane_tolerances ? { balancePlaneTolerancesKgMm: n.plane_tolerances } : {}),
        ...(n.weight_radii ? { counterweightRadiiMm: n.weight_radii } : {}),
        ...(n.weight_mass_limits ? { counterweightMassLimitsKg: n.weight_mass_limits } : {}),
        ...(n.installed_weights
          ? {
              installedCounterweights: n.installed_weights.map(([massBoundsKg, ...radialOffsetBoundsMm]) => ({
                massBoundsKg,
                radialOffsetBoundsMm,
              })),
            }
          : {}),
        surface,
        includeAxisRadiusOfGyration: n.radius_of_gyration ?? false,
        contours: n.contours,
        toleranceMm2: n.tolerance_mm2,
        toleranceUv: n.tolerance_uv,
        maxWork: n.max_work,
        maxSurfaceCells: n.max_surface_cells,
        maxTrimCells: n.max_trim_cells,
        componentDensities: n.component_densities.map(([outerContour, lo, hi]) => ({
          outerContour,
          densityBoundsKgPerMm2: [lo, hi],
        })),
        ...(n.plane_point ? { centerOfMassPlane: { pointMm: n.plane_point, normal: n.plane_normal } } : {}),
        ...(n.axis_point ? { inertiaAxis: { pointMm: n.axis_point, direction: n.axis_vector } } : {}),
        ...(n.reference_point ? { inertiaReferencePointMm: n.reference_point } : {}),
        ...(n.moment_tolerance === undefined ? {} : { momentToleranceKgMm2: n.moment_tolerance }),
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

/** UV edges, seams, clock charts and relaid trims. */
export function buildUvChart(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, transferredTrimLoops, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'pullback_curve_to_uv': {
      const { op, id: _id, input, target_geometry, ...args } = n
      const { pcurve, ...report } = callGeometryRust<{ pcurve: NurbsCurve | null; status: string }>(op, {
        curve: needCurve(input),
        surface: needSurface(target_geometry),
        ...args,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      if (!pcurve) throw new Error('Curve lift is unproven: ' + report.status)
      result = { kind: 'curve', data: pcurve }
      break
    }
    case 'bevel_offset_wire': {
      const { op, input, distance_mm, tolerance_mm, max_cells, piece } = n
      const { curves, report } = callGeometryRust<{ curves: NurbsCurve[]; report: object }>('curve_offset_bevel_wire', {
        curve: needCurve(input),
        distance: distance_mm,
        toleranceMm: tolerance_mm,
        maxCells: max_cells,
      })
      const curve = curves[piece]
      if (!curve) throw new Error('Offset wire piece index is outside the returned wire')
      constructionReports[key] = {
        measurement: { operation: op, report: { ...report, piece, pieceCount: curves.length } },
      }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'lift_uv_edge': {
      const surface = needSurface(n.target_geometry)
      const source = needCurve(n.input)
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; workUsed: number }>(n.op, {
        surface,
        source,
        piece: n.piece,
        max_work: n.max_work,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'check_seam_gap':
    case 'check_seam_angle':
    case 'isolate_seam_gap':
    case 'isolate_seam_angle':
    case 'verify_uv_edge':
    case 'compare_seam_orientations':
    case 'compare_uv_traces':
    case 'compare_uv_tangents': {
      const surface = needSurface(n.input)
      const args =
        n.op === 'verify_uv_edge'
          ? { edge: needCurve(n.target_geometry) }
          : { right: needSurface(n.target_geometry), right_trace: needCurve(n.inputs[1]) }
      const report = callGeometryRust<object>(n.op, {
        surface,
        trace: needCurve(n.inputs[0]),
        max_work: n.max_work,
        ...args,
        ...('tolerance_mm' in n ? { tolerance_mm: n.tolerance_mm } : {}),
        ...('min_cosine_squared' in n ? { min_cosine_squared: n.min_cosine_squared } : {}),
        ...('parameter_width' in n ? { parameter_width: n.parameter_width } : {}),
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'affine_clock_curve':
    case 'piecewise_clock_curve':
    case 'relayout_clock_curve':
    case 'certify_uv_chart':
    case 'classify_uv_seam':
    case 'isolate_uv_line':
    case 'isolate_uv_seam':
    case 'split_uv_seam':
    case 'transfer_uv_grid_piece':
    case 'pullback_uv_clock':
    case 'mobius_bezier_curve':
    case 'mobius_spline_curve':
    case 'fit_mobius_curve': {
      const { op, input, id: _id, ...settings } = n
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; workUsed: number }>(op, {
        source: needCurve(input),
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'affine_clock_surface':
    case 'piecewise_clock_surface':
    case 'relayout_clock_surface':
    case 'mobius_bezier_surface':
    case 'mobius_spline_surface':
    case 'fit_mobius_surface': {
      const { op, input, id: _id, ...settings } = n
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface; workUsed: number }>(op, {
        source: needSurface(input),
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'relayout_trim_surface':
    case 'relayout_trim_piece':
    case 'affine_trim_surface':
    case 'transpose_trim_surface':
    case 'remap_trim_surface':
    case 'reclock_trim_surface':
    case 'affine_trim_piece':
    case 'transpose_trim_piece':
    case 'remap_trim_piece':
    case 'reclock_trim_piece': {
      const { input, loops, op, id: _id, ...settings } = n
      const args = { source: needSurface(input), loops: loops.map(loop => loop.map(needCurve)), ...settings }
      if (
        op === 'reclock_trim_piece' ||
        op === 'relayout_trim_piece' ||
        op === 'affine_trim_piece' ||
        op === 'transpose_trim_piece' ||
        op === 'remap_trim_piece'
      ) {
        const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; workUsed: number }>(op, args)
        constructionReports[key] = { measurement: { operation: op, report } }
        result = { kind: 'curve', data: curve }
      } else {
        const { surface, ...report } = callGeometryRust<{
          surface: NurbsSurface
          trimLoops?: NurbsCurve[][]
          workUsed: number
        }>(op, args)
        if (report.trimLoops) transferredTrimLoops.set(key, report.trimLoops)
        constructionReports[key] = { measurement: { operation: op, report } }
        result = { kind: 'surface', data: surface }
      }
      break
    }
    default:
      return undefined
  }
  return result
}
