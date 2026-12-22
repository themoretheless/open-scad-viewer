import { callGeometryRust } from '../../../kernel/geometry/kernel'
import type { Value } from '../../rushGraphNurbsKernel'
import type { NurbsBrep } from '../../../kernel/geometry/brep'
import type { NurbsCurve } from '../../../kernel/nurbsCurve'
import type { NurbsSurface } from '../../../kernel/nurbsSurface'
import { formulaNurbsCurve, formulaNurbsSurface } from '../../../kernel/nurbsConstructors'
import { inspectPolygonMesh, normalizePolygonMesh } from '../../../kernel/geometry/polygon'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Profile solids and primitives fitted to sections and point clouds. */
export function buildProfileAndCloudFit(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'build_parallel_sweep_overlap':
    case 'build_profile_boolean_solid': {
      const { op, id: _id, ...settings } = n
      const { model, report } = callGeometryRust<{ model: NurbsBrep; report: object }>(op, settings)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'triangulate_planar_path':
    case 'measure_path_second_moments':
    case 'bound_path_principal_moments':
    case 'measure_region_mass':
    case 'intersect_transverse_profiles':
    case 'measure_profile_overlap_area':
    case 'measure_profile_overlap_centroid':
    case 'classify_profile_overlap':
    case 'decompose_profile_boolean':
    case 'extract_profile_boolean_edges':
    case 'assemble_profile_boolean_loops':
    case 'triangulate_profile_boolean':
    case 'measure_profile_extrusion_inertia':
    case 'locate_profile_extrusion_points':
    case 'section_profile_extrusion':
    case 'section_profile_extrusion_parallel':
    case 'split_profile_extrusion_volume':
    case 'measure_parallel_sweep_overlap':
    case 'mesh_parallel_sweep_overlap':
    case 'clip_profile_extrusion_path':
    case 'bound_profile_extrusion_area':
    case 'extrude_profile_boolean_shell':
    case 'decompose_profile_overlap':
    case 'clip_path_to_perforated_region':
    case 'measure_region_second_moments':
    case 'measure_planar_path_area':
    case 'measure_planar_path_centroid':
    case 'simplify_exact_path':
    case 'project_to_planar_region':
    case 'project_point_to_path':
    case 'locate_planar_path_points':
    case 'clip_path_to_planar_region':
    case 'intersect_spatial_paths':
    case 'node_spatial_path':
    case 'find_path_self_intersections':
    case 'measure_spatial_path_distance':
    case 'simplify_path_with_tolerance': {
      const { op, id: _id, ...settings } = n
      const { curve, report } = callGeometryRust<{ curve: NurbsCurve; report: object }>(op, settings)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'fit_cst_sides':
    case 'naca_five_digit_profile':
    case 'cst_spline_profile':
    case 'cst_section_integrals': {
      const { op, id: _id, ...settings } = n
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; chordMm: number }>(op, settings)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'fit_sphere_cloud':
    case 'fit_cylinder_cloud':
    case 'fit_cone_cloud':
    case 'fit_torus_cloud':
    case 'fit_plane_cloud': {
      const { id: _id, op, ...settings } = n
      const { surface, ...report } = callGeometryRust<{
        surface: NurbsSurface
        rmsMm: number
        maxDeviationMm: number
      }>(op, settings)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'detect_cloud_primitives':
    case 'orient_cloud_normals':
    case 'segment_point_cloud': {
      const { op, id: _id, input, ...options } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, options)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'fit_surface_cloud': {
      const { op, points, controls_u, controls_v } = n
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface }>('surface_fit_cloud_certified', {
        points,
        controlsU: controls_u,
        controlsV: controls_v,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Fitted, simplified, sampled and formula curves and surfaces. */
export function buildApproximation(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'curve_from_curvature_samples': {
      const { id: _id, op, ...options } = n
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; fitConverged: boolean }>(op, options)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'fit_biarc_piece': {
      const { id: _id, input, op, ...options } = n
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; pieces: number }>(op, {
        curve: needCurve(input),
        ...options,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'simplify_linear_curve':
    case 'extend_terminal_curve': {
      const { op, id: _id, input, ...options } = n
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; complete?: boolean; stable?: boolean }>(op, {
        curve: needCurve(input),
        ...options,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'extend_surface_boundary': {
      const { op, id: _id, input, ...options } = n
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface; stable: boolean }>(op, {
        surface: needSurface(input),
        ...options,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'shared_patch_mesh': {
      const { id: _id, input, inputs, op, ...options } = n
      const { positions, indices, faceIds, ...report } = callGeometryRust<{
        positions: number[]
        indices: number[]
        faceIds: number[]
        errorUpperMm: number
      }>(op, { surfaces: [input, ...inputs].map(needSurface), ...options })
      const mesh = normalizePolygonMesh({ positions, indices, faceIds, sharedPatchVertices: true as const })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'mesh', data: { ...mesh, report: inspectPolygonMesh(mesh) } }
      break
    }
    case 'bounded_curve_chord': {
      const { id: _id, input, op, ...options } = n
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; errorUpperMm: number; cells: number }>(op, {
        curve: needCurve(input),
        ...options,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'bounded_surface_mesh': {
      const { id: _id, input, op, ...options } = n
      const { positions, indices, uv, ...report } = callGeometryRust<{
        positions: number[]
        indices: number[]
        uv: number[]
        errorUpperMm: number
        cells: number
      }>(op, { surface: needSurface(input), ...options })
      const mesh = normalizePolygonMesh({ positions, indices, uv })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'mesh', data: { ...mesh, report: inspectPolygonMesh(mesh) } }
      break
    }
    case 'compress_tensor_surface':
    case 'compress_tensor_surface_batch': {
      const settings =
        n.op === 'compress_tensor_surface'
          ? { source: needSurface(n.input) }
          : { surfaces: [n.input, ...n.inputs].map(needSurface), patch_index: n.patch_index }
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface; workUsed: number }>(n.op, {
        ...settings,
        max_work: n.max_work,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'brep_section_blade': {
      const { op, blade_stations } = n
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep }>(op, { blade_stations })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'wing_loft_surface': {
      const { op, id: _id, inputs, ...args } = n
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface }>(op, {
        profiles: inputs.map(needCurve),
        ...args,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'approximate_function_surface': {
      const { op, id: _id, ...args } = n
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface }>(op, args)
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'formula_surface':
      result = { kind: 'surface', data: formulaNurbsSurface(n.domain, n.expressions) }
      break
    case 'formula_curve':
      result = { kind: 'curve', data: formulaNurbsCurve(n.domain, n.expressions) }
      break
    default:
      return undefined
  }
  return result
}

/** Fillet, spring, blend and offset surfaces. */
export function buildBlendSurface(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'rolling_ball_fillet_surface':
    case 'variable_radius_fillet_surface': {
      const { op, id: _id, input, target_geometry, ...settings } = n
      const { surface, ...report } = callGeometryRust<{
        surface: NurbsSurface | null
        failure: { detail: string } | null
      }>(op, { surface: needSurface(input), target: needSurface(target_geometry), ...settings })
      if (!surface) throw new Error(report.failure?.detail ?? 'Could not construct the rolling-ball surface')
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'profile_spring_surface':
    case 'sphere_envelope_surface': {
      const { op, id: _id, input } = n
      const args =
        n.op === 'profile_spring_surface'
          ? {
              profile: needCurve(input),
              center: n.center,
              radius: n.radius,
              height: n.height,
              turns: n.turns,
              phase_degrees: n.phase_degrees,
              tolerance_mm: n.tolerance_mm,
              max_spans: n.max_spans,
            }
          : {
              path: needCurve(input),
              radius_curve: needCurve(n.target_geometry),
              normal: n.normal,
              tolerance_mm: n.tolerance_mm,
              max_patches: n.max_patches,
              max_domain_cells: n.max_domain_cells,
            }
      const { patches, ...report } = callGeometryRust<{ patches: NurbsSurface[] }>(op, args)
      if (!patches.length) throw new Error('Could not prove the sphere envelope domain: ' + JSON.stringify(report))
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'patches', data: { patches, faceIds: patches.map((_, i) => i) } }
      break
    }
    case 'blend_surface_boundaries': {
      const { op, id: _id, input, target_geometry, ...settings } = n
      const { patches, ...report } = callGeometryRust<{ patches: NurbsSurface[] }>(op, {
        surface: needSurface(input),
        target: needSurface(target_geometry),
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'patches', data: { patches, faceIds: patches.map((_, i) => i) } }
      break
    }
    case 'offset_nurbs_surface': {
      const { op, id: _id, input, ...settings } = n
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface }>(op, {
        surface: needSurface(input),
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    default:
      return undefined
  }
  return result
}
