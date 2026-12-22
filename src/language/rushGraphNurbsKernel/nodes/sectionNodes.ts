import { callGeometryRust } from '../../../kernel/geometry/kernel'
import type { Value } from '../../rushGraphNurbsKernel'
import type { NurbsBrep } from '../../../kernel/geometry/brep'
import type { NurbsCurve } from '../../../kernel/nurbsCurve'
import type { NurbsSurface } from '../../../kernel/nurbsSurface'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Plane strips, plane sections and plane charts. */
export function buildPlaneSection(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, transferredTrimLoops, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'split_periodic_plane_strip':
    case 'split_cell_by_plane': {
      const { id: _id, op, input, ...settings } = n
      const surface = needSurface(input)
      const report = callGeometryRust<{ trimLoops: NurbsCurve[][]; workUsed: number }>(op, {
        surface,
        ...settings,
      })
      transferredTrimLoops.set(key, report.trimLoops)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'store_plane_branch':
    case 'store_closed_plane_piece':
    case 'pair_plane_branch': {
      const { id: _id, op, input, ...settings } = n
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; workUsed: number }>(op, {
        surface: needSurface(input),
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'close_plane_strip':
    case 'stitch_plane_strip':
    case 'trace_plane_strip':
    case 'sample_plane_branch':
    case 'plane_branch_uv_polyline':
    case 'plane_branch_xyz_polyline':
    case 'audit_plane_side':
    case 'refine_plane_side':
    case 'audit_plane_graphs': {
      const { id: _id, op, input, ...settings } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { surface, ...settings })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'parallel_plane_sections':
    case 'parallel_section_piece': {
      const { id: _id, op, input, ...settings } = n
      const surface = needSurface(input)
      const { curve, ...report } = callGeometryRust<{
        curve: NurbsCurve | null
        complete: boolean
        sections: object[]
      }>(op, { surface, ...settings })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = curve ? { kind: 'curve', data: curve } : { kind: 'surface', data: surface }
      break
    }
    case 'classify_face_section':
    case 'clip_plane_section':
    case 'build_plane_section_segments': {
      const surface = needSurface(n.input)
      const report = callGeometryRust<object>(n.op, {
        source: surface,
        right: needSurface(n.target_geometry),
        loops: n.loops.map(r => r.map(needCurve)),
        left_loop_count: n.left_loop_count,
        parameter_width: n.parameter_width,
        tolerance_uv: n.tolerance_uv,
        max_winding_cells: n.max_winding_cells,
        max_work: n.max_work,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'intersect_support_planes': {
      const surface = needSurface(n.input)
      const report = callGeometryRust<object>(n.op, {
        source: surface,
        right: needSurface(n.target_geometry),
        max_work: n.max_work,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'active_surface_hull':
    case 'project_plane_chart':
    case 'lift_plane_chart':
    case 'shared_plane_chart': {
      const args =
        n.op === 'shared_plane_chart'
          ? { others: n.inputs.map(needSurface), patch_index: n.patch_index }
          : n.op === 'lift_plane_chart'
            ? { edited: needSurface(n.target_geometry) }
            : {}
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface; workUsed: number }>(n.op, {
        source: needSurface(n.input),
        max_work: n.max_work,
        ...args,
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

/** Planar offsets, fills, matched sections and routed tubes. */
export function buildPlanarToolpath(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'clean_offset_boundary':
    case 'planar_toolpath_edge': {
      const { input, inputs, id: _id, op, ...settings } = n
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve | null; stop: string }>(op, {
        curves: [input, ...inputs].map(needCurve),
        ...settings,
      })
      if (!curve) throw new Error(op + ': ' + report.stop)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'orient_fill_contour': {
      const { id: _id, op, input, inputs, ...parameters } = n
      const delivery = callGeometryRust<{ curve: NurbsCurve; report: object }>(op, {
        curves: [input, ...inputs].map(id => needCurve(id)),
        ...parameters,
      })
      constructionReports[key] = { measurement: { operation: op, report: delivery.report } }
      result = { kind: 'curve', data: delivery.curve }
      break
    }
    case 'embed_xy_curve': {
      result = {
        kind: 'curve',
        data: callGeometryRust<NurbsCurve>(n.op, { curve: needCurve(n.input), height: n.height }),
      }
      break
    }
    case 'planar_offset_piece': {
      const { curves, report } = callGeometryRust<{ curves: NurbsCurve[]; report: object }>('curve_offset_bounded', {
        curve: needCurve(n.input),
        distance: n.distance_mm,
        toleranceMm: n.tolerance_mm,
        maxCells: n.max_cells,
      })
      const curve = curves[n.piece]
      if (!curve) throw new Error('Selected offset piece is outside the constructed curve list')
      constructionReports[key] = {
        measurement: { operation: n.op, report: { ...report, pieces: curves.length } },
      }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'planar_knot_miter': {
      const { input, id: _id, op, ...args } = n
      const { curve, ...report } = callGeometryRust<{
        curve: NurbsCurve
        points: number[][]
        errorUpperMm: number
      }>(op, { curve: needCurve(input), ...args })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'phase_aligned_section': {
      const { id: _id, op, input, inputs, ...options } = n
      const { curve, phases } = callGeometryRust<{ curve: NurbsCurve | null; phases: { status: string }[] }>(op, {
        curves: [input, ...inputs].map(needCurve),
        ...options,
      })
      if (!curve) throw new Error('Section phase alignment unresolved: ' + phases.map(p => p.status).join(', '))
      constructionReports[key] = { measurement: { operation: op, report: { phases } } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'compatible_section':
    case 'oriented_section': {
      const { id: _id, op, input, inputs, ...options } = n
      const { curve, ...report } = callGeometryRust<{
        curve: NurbsCurve
        degree: number
        knots: number[]
        orientation?: string
      }>(op, {
        curves: [input, ...inputs].map(needCurve),
        ...options,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'routed_tube_pair':
    case 'routed_tube_bundle': {
      const { id: _id, op, input, inputs, ...settings } = n
      const curve = needCurve(input)
      const report = callGeometryRust<object>(op, { ...settings, curves: [curve, ...inputs.map(needCurve)] })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Path clipping and solids closed from section wires. */
export function buildSectionSolid(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needBrep, transferredTrimLoops, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'clip_common_path':
    case 'clip_union_path':
    case 'subtract_path_cutters':
    case 'classify_path_membership':
    case 'bound_overlap_lengths':
    case 'recover_overlap_paths': {
      const { id: _id, op, input, inputs, ...settings } = n
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep; workUsed: number }>(op, {
        source: needBrep(input),
        others: inputs.map(needBrep),
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'build_expanded_plane_solid':
    case 'build_outward_plane_solid':
    case 'build_section_solid':
    case 'infer_rim_planes':
    case 'close_inferred_rims':
    case 'close_bounded_inferred_rims':
    case 'inspect_inferred_solid':
    case 'build_outward_inferred_solid':
    case 'build_expanded_solid':
    case 'build_inferred_solid':
    case 'close_expanded_planes':
    case 'project_polyhedral_body':
    case 'measure_polyhedral_frame':
    case 'measure_polyhedral_axis_gap':
    case 'section_polyhedral_faces':
    case 'assemble_polyhedral_section_loops':
    case 'measure_polyhedral_section_area':
    case 'measure_polyhedral_section_centroid':
    case 'bound_polyhedral_section_perimeter':
    case 'clip_polyhedral_segment':
    case 'locate_polyhedral_point':
    case 'measure_polyhedral_boundary_distance':
    case 'measure_polyhedral_signed_distance':
    case 'sample_polyhedral_signed_distances':
    case 'measure_swept_ball_gap':
    case 'bound_path_material_length':
    case 'clip_exterior_path':
    case 'clip_interior_path':
    case 'partition_solid_path':
    case 'bound_path_length_breakdown':
    case 'find_path_face_contacts':
    case 'recover_material_path':
    case 'clip_path_to_material':
    case 'find_path_boundary_events':
    case 'measure_swept_path_gap':
    case 'classify_swept_path_material':
    case 'bound_swept_first_contact':
    case 'bound_swept_face_ranges':
    case 'measure_polyhedral_ball_clearance':
    case 'locate_section_point':
    case 'measure_section_contour_distance':
    case 'measure_section_material_distance':
    case 'clip_section_segment':
    case 'clip_section_polyline':
    case 'measure_section_path_length':
    case 'classify_polyhedral_plane':
    case 'intersect_polyhedral_edges':
    case 'measure_polyhedral_volume':
    case 'measure_polyhedral_centroid':
    case 'measure_polyhedral_inertia':
    case 'measure_polyhedral_face_areas':
    case 'bound_polyhedral_area':
    case 'bound_polyhedral_edge_length':
    case 'close_section_planes':
    case 'build_bounded_section_solid':
    case 'close_bounded_planes':
    case 'attach_expanded_rims':
    case 'attach_section_rims':
    case 'discover_expanded_rims':
    case 'discover_section_rims':
    case 'attach_bounded_rims':
    case 'discover_bounded_rims': {
      const { id: _id, op, input, ...settings } = n
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep; workUsed: number }>(op, {
        source: needBrep(input),
        ...settings,
        ...(n.op === 'measure_polyhedral_axis_gap' ? { target: needBrep(n.target_geometry) } : {}),
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'expanded_section_sheets':
    case 'section_brep_sheets':
    case 'bounded_section_brep_sheets': {
      const { id: _id, op, input, inputs, loops, ...settings } = n
      const rings = [[input, ...inputs], ...loops].map(r => r.map(needCurve))
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep; workUsed: number }>(op, {
        rings,
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'cap_section_wire':
    case 'cap_section_holes':
    case 'arrange_section_caps': {
      const { id: _id, op, input, inputs, ...settings } = n
      const rings = [[input, ...inputs], ...('loops' in n ? n.loops : [])].map(r => r.map(needCurve))
      const { surface, ...report } = callGeometryRust<{
        surface: NurbsSurface
        trimLoops: NurbsCurve[][]
        workUsed: number
      }>(op, { ...settings, rings })
      transferredTrimLoops.set(key, report.trimLoops)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Areas, moments and material of planar sections. */
export function buildSectionMeasure(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'exact_wire_area':
    case 'bound_wire_moments':
    case 'exact_wire_mass':
    case 'exact_wire_inertia': {
      const curve = needCurve(n.input)
      const report = callGeometryRust<object>(n.op, {
        outer: [curve, ...n.inputs.map(needCurve)],
        holes: 'loops' in n ? n.loops.map(r => r.map(needCurve)) : [],
        ...(n.op === 'bound_wire_moments'
          ? { chart_origin: n.chart_origin, moment_tolerances: n.moment_tolerances, max_cells: n.max_cells }
          : { max_work: n.max_work }),
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'bound_world_face_mass':
    case 'bound_principal_face_moments':
    case 'bound_principal_face_directions':
    case 'world_face_mass':
    case 'principal_face_moments':
    case 'principal_face_directions':
    case 'coplanar_ray_contacts':
    case 'coplanar_ray_partition':
    case 'cast_trimmed_face_ray':
    case 'planar_face_perimeter':
    case 'planar_boundary_distance':
    case 'planar_material_distance':
    case 'signed_planar_face_area': {
      const surface = needSurface(n.input)
      const report = callGeometryRust<object>(n.op, {
        source: surface,
        loops: n.loops.map(r => r.map(needCurve)),
        ...('tolerance_mm' in n ? { tolerance_mm: n.tolerance_mm, max_cells: n.max_cells } : {}),
        ...('parameter_width' in n ? { parameter_width: n.parameter_width } : {}),
        ...('ray_direction' in n ? { ray_direction: n.ray_direction } : {}),
        ...('query_point' in n ? { query_point: n.query_point } : {}),
        ...('max_winding_cells' in n ? { tolerance_uv: n.tolerance_uv, max_winding_cells: n.max_winding_cells } : {}),
        ...('moment_tolerances' in n
          ? { chart_origin: n.chart_origin, moment_tolerances: n.moment_tolerances, max_cells: n.max_cells }
          : {}),
        ...(n.op === 'signed_planar_face_area' ? { tolerance_mm2: n.tolerance_mm2, max_cells: n.max_cells } : {}),
        max_work: n.max_work,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'project_planar_wire':
    case 'lift_planar_wire': {
      const grouping =
        n.op === 'project_planar_wire'
          ? {
              others: n.inputs.map(needSurface),
              contour_counts: n.contour_counts,
              patch_index: n.patch_index,
            }
          : {}
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; workUsed: number }>(n.op, {
        source: needSurface(n.input),
        loops: n.loops.map(r => r.map(needCurve)),
        loop_index: n.loop_index,
        piece: n.piece,
        max_work: n.max_work,
        ...grouping,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'material_segment_curve':
    case 'store_section_edge':
    case 'optimize_section_edge':
    case 'store_section_edges': {
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; workUsed: number }>(n.op, {
        source: needSurface(n.input),
        right: needSurface(n.target_geometry),
        loops: n.loops.map(r => r.map(needCurve)),
        left_loop_count: n.left_loop_count,
        ...('endpoint_tolerance' in n
          ? { endpoint_tolerance: n.endpoint_tolerance }
          : { parameter_width: n.parameter_width }),
        tolerance_uv: n.tolerance_uv,
        max_winding_cells: n.max_winding_cells,
        edge_index: n.edge_index,
        tolerance_mm: n.tolerance_mm,
        max_work: n.max_work,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'classify_section_gaps':
    case 'assemble_section_material':
    case 'build_material_segments':
    case 'measure_section_material':
    case 'partition_face_events':
    case 'enclose_face_events':
    case 'match_quadratic_contacts':
    case 'shared_boundary_spans':
    case 'shared_boundary_contacts':
    case 'refine_boundary_section':
    case 'resolve_boundary_section':
    case 'bound_boundary_section': {
      const surface = needSurface(n.input)
      const report = callGeometryRust<object>(n.op, {
        source: surface,
        right: needSurface(n.target_geometry),
        loops: n.loops.map(r => r.map(needCurve)),
        left_loop_count: n.left_loop_count,
        max_work: n.max_work,
        ...('max_winding_cells' in n ? { tolerance_uv: n.tolerance_uv, max_winding_cells: n.max_winding_cells } : {}),
        ...('endpoint_tolerance' in n ? { endpoint_tolerance: n.endpoint_tolerance } : {}),
        ...('max_passes' in n ? { max_passes: n.max_passes } : {}),
        ...('xyz_tolerance' in n ? { xyz_tolerance: n.xyz_tolerance } : {}),
        ...('parameter_width' in n ? { parameter_width: n.parameter_width } : {}),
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
