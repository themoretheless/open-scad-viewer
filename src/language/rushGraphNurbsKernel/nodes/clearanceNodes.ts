import { callGeometryRust } from '../../../kernel/geometry/kernel'
import type { Value } from '../../rushGraphNurbsKernel'
import type { NurbsCurve } from '../../../kernel/nurbsCurve'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Gaps, clearances and intersections between curves, patches and faces. */
export function buildSurfaceGapQuery(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'curve_patch_clearance':
    case 'patch_pair_clearance':
    case 'trimmed_face_clearance':
    case 'curve_trimmed_face_distance':
    case 'swept_ball_face_clearance': {
      const { id: _id, op, input, inputs, ...settings } = n
      const surface = needSurface(input)
      const target = inputs[0]
      const pair = op === 'patch_pair_clearance' || op === 'trimmed_face_clearance'
      const geometry = pair ? { other_surface: needSurface(target) } : { curve: needCurve(target) }
      const loops = 'loops' in settings ? settings.loops.map(loop => loop.map(needCurve)) : []
      const split = 'first_count' in settings ? settings.first_count : loops.length
      if (op === 'trimmed_face_clearance' && split >= loops.length)
        throw new Error('Each trimmed face needs a boundary')
      const report = callGeometryRust<object>(op, {
        ...settings,
        surface,
        ...geometry,
        loops: loops.slice(0, split),
        other_loops: loops.slice(split),
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'surface_gap_pair_distance': {
      const { op, id: _id, input, target_geometry, ...settings } = n
      const surface = needSurface(input)
      const target = needSurface(target_geometry)
      const report = callGeometryRust<object>(op, { surface, target, ...settings })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'order_boundary_contacts': {
      const { op, input, clocks, isolate, max_work } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { clocks, isolate, max_work })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'inspect_surface_intersection': {
      const { op, input, target_geometry } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { surface, target: needSurface(target_geometry) })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'trace_geodesic': {
      const { op, id: _id, input, return_field, ...settings } = n
      const surface = needSurface(input)
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve | null; stop: string }>(op, {
        surface,
        ...settings,
        return_field,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      if (return_field && !curve) throw new Error('Geodesic has no usable path: ' + report.stop)
      result = curve ? { kind: 'curve', data: curve } : { kind: 'surface', data: surface }
      break
    }
    case 'surface_gap_world_polyline': {
      const { op, id: _id, input, return_field, ...settings } = n
      const surface = needSurface(input)
      const { curve, ...report } = callGeometryRust<{
        curve: NurbsCurve | null
        worldErrorUpperMm: number[] | null
      }>(op, { surface, ...settings, return_field })
      constructionReports[key] = { measurement: { operation: op, report } }
      if (return_field && !curve) throw new Error('The selected cell has no certified world polyline')
      result = return_field && curve ? { kind: 'curve', data: curve } : { kind: 'surface', data: surface }
      break
    }
    case 'surface_umbilic_cells':
    case 'surface_umbilic_regions':
    case 'surface_gap_comparison':
    case 'surface_gap_ranges':
    case 'surface_gap_regions':
    case 'surface_gap_edge_roots':
    case 'surface_gap_contour_graph':
    case 'surface_gap_contour_samples':
    case 'surface_gap_world_length':
    case 'surface_gap_plane_section':
    case 'surface_gap_world_distance':
    case 'surface_gap_world_bounds':
    case 'surface_gap_uv_polyline':
    case 'surface_gap_adaptive_polyline':
    case 'surface_gap_second_derivative':
    case 'surface_gap_second_order_polyline':
    case 'surface_gap_contour_slope':
    case 'surface_cell_interpolation_error':
    case 'surface_triangle_interpolation_error':
    case 'surface_grid_interpolation_error': {
      const { op, input, id: _id, ...settings } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, { surface, ...settings })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'surface_quadric_support': {
      const surface = needSurface(n.input)
      const report = callGeometryRust<object>(n.op, {
        surface,
        quadric: n.quadric,
        max_work: n.max_work,
        max_cells: n.max_cells,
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

/** Clearances of bodies moving through a scene. */
export function buildMotionClearance(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'minimum_variable_scene_gap':
    case 'minimum_profiled_scene_gap':
    case 'minimum_mixed_gap':
    case 'variable_scene_clearance':
    case 'profiled_scene_clearance':
    case 'mixed_path_clearance':
    case 'violation_path_length':
    case 'violation_obstacle_lengths':
    case 'violation_path_duration':
    case 'chain_violation_duration':
    case 'last_chain_violation':
    case 'chain_clearance_timeline':
    case 'longest_chain_violation':
    case 'minimum_synchronized_gap':
    case 'synchronized_contact_intervals':
    case 'minimum_tool_pair_gap':
    case 'tool_pair_intervals':
    case 'first_tool_pair_contact':
    case 'last_tool_pair_contact':
    case 'tool_contact_duration':
    case 'longest_tool_contact':
    case 'peak_tool_pair_count':
    case 'simultaneous_tool_duration':
    case 'simultaneous_tool_windows':
    case 'peak_tool_contacts':
    case 'tool_pairs_at_time':
    case 'minimum_scheduled_gap':
    case 'scheduled_contact_intervals':
    case 'held_contact_intervals':
    case 'minimum_held_gap':
    case 'minimum_affine_gap':
    case 'affine_contact_intervals':
    case 'first_chain_violation':
    case 'minimum_chain_gap':
    case 'mixed_margin_clearance':
    case 'minimum_variable_sphere_gap':
    case 'minimum_sphere_gap':
    case 'minimum_box_gap':
    case 'minimum_oriented_box_gap':
    case 'minimum_capsule_gap':
    case 'variable_sphere_clearance':
    case 'angular_speed_limit':
    case 'angular_acceleration_limit':
    case 'angular_jerk_limit':
    case 'orientation_sector':
    case 'relative_orientation_sector':
    case 'relative_angular_limits':
    case 'orientation_winding':
    case 'curve_winding_at_point':
    case 'contour_fill_at_point':
    case 'curve_winding_over_box':
    case 'contour_box_distance':
    case 'contour_disk_distance':
    case 'contour_capsule_distance':
    case 'contour_rectangle_distance':
    case 'planar_contour_sets_distance':
    case 'contour_placement':
    case 'contour_nesting':
    case 'contour_fill_area':
    case 'contour_fill_centroid':
    case 'contour_central_moments':
    case 'contour_principal_moments':
    case 'contour_principal_axes':
    case 'contour_nonzero_area':
    case 'contour_fill_perimeter':
    case 'contour_fill_topology':
    case 'contour_boundary_signed_distance':
    case 'contour_hierarchy':
    case 'contour_fill_orientations':
    case 'signed_contour_distance':
    case 'contour_fill_over_box':
    case 'signed_contour_box_distance':
    case 'angular_travel':
    case 'relative_angular_travel':
    case 'angular_motion_limits':
    case 'angular_slowdown_bounds':
    case 'angular_duration_bounds':
    case 'angular_motion_deadline':
    case 'sphere_path_clearance':
    case 'capsule_path_clearance':
    case 'box_path_clearance':
    case 'oriented_box_path_clearance':
    case 'first_sphere_contact':
    case 'minimum_sphere_partition_gap':
    case 'point_workspace':
    case 'point_obstacles':
    case 'ball_obstacles':
    case 'profiled_ball_workspace':
    case 'minimum_profiled_ball_workspace':
    case 'ball_workspace':
    case 'capsule_workspace':
    case 'profiled_hull_workspace':
    case 'minimum_profiled_hull_workspace':
    case 'rotating_hull_workspace':
    case 'minimum_rotating_hull_gap':
    case 'profiled_rotating_workspace':
    case 'minimum_profiled_rotating_gap':
    case 'hull_workspace':
    case 'rotating_hull_obstacles':
    case 'rounded_rotating_obstacles':
    case 'rotating_face_obstacles':
    case 'rotating_corner_obstacles':
    case 'rotating_asymmetric_obstacles':
    case 'rotating_skew_obstacles':
    case 'rotating_chord_obstacles':
    case 'rotating_clipped_chord_obstacles':
    case 'rotating_exact_chord_obstacles':
    case 'profiled_rotating_obstacles':
    case 'hull_obstacles':
    case 'partition_axis_position':
    case 'partition_axis_positions':
    case 'partition_trajectory_bounds':
    case 'check_timed_chain':
    case 'inspect_knot_turns':
    case 'inspect_join_turn':
    case 'inspect_chain_turns':
    case 'inspect_knot_jumps':
    case 'inspect_timed_knot_jumps':
    case 'inspect_motion_join':
    case 'inspect_motion_chain': {
      const curve = needCurve(n.input)
      let report: object
      if ('inputs' in n) {
        const { id: _id, input: _input, inputs, op, ...parameters } = n
        report = callGeometryRust<object>(op, {
          curves: [curve, ...inputs.map(id => needCurve(id))],
          ...parameters,
        })
      } else {
        const { id: _id, input: _input, op, ...parameters } = n
        report = callGeometryRust<object>(op, { curve, ...parameters })
      }
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    default:
      return undefined
  }
  return result
}
