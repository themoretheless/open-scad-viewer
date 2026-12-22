import { reparameterizeNurbsCurveExact } from '../../../kernel/nurbsFoundation'
import { approximateCurveEdit, approximateSurfaceEdit } from '../approximateEdits'
import { callGeometryRust } from '../../../kernel/geometry/kernel'
import type { Value } from '../../rushGraphNurbsKernel'
import {
  decomposeNurbsCurve,
  splitNurbsCurve,
  elevateNurbsCurve,
  insertNurbsKnot,
  editNurbsCurveWeights,
  relocateNurbsCurveSeam,
  curveExactInsertKnot,
  curveExactRemoveKnot,
  curveExactReduceDegree,
  curveNormalizeWeights,
  curveCancelFactor,
  curveExactSplit,
  curveExactRestrict,
  curveExactPartition,
  curveExactElevate,
  reverseNurbsCurve,
  trimNurbsCurve,
  validateNurbsCurve,
} from '../../../kernel/nurbsCurve'
import type { NurbsCurve } from '../../../kernel/nurbsCurve'
import {
  elevateNurbsSurface,
  insertNurbsSurfaceKnot,
  isoNurbsCurve,
  editNurbsSurfaceWeights,
  relocateNurbsSurfaceSeam,
  surfaceExactInsertKnot,
  surfaceExactRemoveKnot,
  surfaceExactReduceDegree,
  surfaceCancelFactor,
  reverseNurbsSurface,
  splitNurbsSurface,
  transposeNurbsSurface,
  decomposeNurbsSurface,
  trimNurbsSurface,
  validateNurbsSurface,
} from '../../../kernel/nurbsSurface'
import type { NurbsSurface } from '../../../kernel/nurbsSurface'
import { composeNurbsCurves } from '../../../kernel/nurbsConstructors'
import { reduceRevolvedSurface } from '../../../kernel/geometry/analyticRecognition'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Edits of one curve or surface: weights, seams, splits and approximate reductions. */
export function buildFreeformEdit(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'curve_compose':
      result = { kind: 'curve', data: composeNurbsCurves(n.inputs.map(needCurve)) }
      break
    case 'curve': {
      const c: NurbsCurve = {
        degree: n.degree,
        knots: n.knots,
        controlPoints: n.control_points,
        weights: n.weights,
        periodic: n.periodic,
      }
      validateNurbsCurve(c)
      result = { kind: 'curve', data: c }
      break
    }
    case 'surface': {
      const s: NurbsSurface = {
        degreeU: n.degree_u,
        degreeV: n.degree_v,
        knotsU: n.knots_u,
        knotsV: n.knots_v,
        controlPoints: n.control_points,
        weights: n.weights,
        periodicU: n.periodic_u,
        periodicV: n.periodic_v,
      }
      validateNurbsSurface(s)
      result = { kind: 'surface', data: s }
      break
    }
    case 'curve_remove_knot':
    case 'curve_reduce_degree':
    case 'curve_rebuild':
      result = { kind: 'curve', data: approximateCurveEdit(needCurve(n.input), n) }
      break
    case 'surface_reduce_revolved': {
      const { surface, ...report } = reduceRevolvedSurface(
        needSurface(n.input),
        n.tolerance_mm,
        n.analytic_tolerance_mm,
        n.max_work,
      )
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'surface_remove_knot':
    case 'surface_reduce_degree':
    case 'surface_rebuild':
      result = { kind: 'surface', data: approximateSurfaceEdit(needSurface(n.input), n) }
      break
    case 'surface_split':
      result = {
        kind: 'surface',
        data: splitNurbsSurface(needSurface(n.input), n.direction, n.parameter)[n.part],
      }
      break
    case 'surface_transpose':
      result = { kind: 'surface', data: transposeNurbsSurface(needSurface(n.input)) }
      break
    case 'surface_bezier_patch': {
      const patch = decomposeNurbsSurface(needSurface(n.input))[n.index]
      if (!patch) throw new Error('Bezier patch index outside surface')
      result = { kind: 'surface', data: patch }
      break
    }
    case 'curve_edit_weights':
      result = { kind: 'curve', data: editNurbsCurveWeights(needCurve(n.input), n.edits) }
      break
    case 'curve_relocate_seam':
      result = {
        kind: 'curve',
        data: relocateNurbsCurveSeam(needCurve(n.input), n.parameter, n.max_deviation, n.max_cells),
      }
      break
    case 'surface_edit_weights':
      result = { kind: 'surface', data: editNurbsSurfaceWeights(needSurface(n.input), n.edits) }
      break
    case 'surface_relocate_seam':
      result = {
        kind: 'surface',
        data: relocateNurbsSurfaceSeam(needSurface(n.input), n.direction, n.parameter, n.max_deviation, n.max_cells),
      }
      break
    case 'curve_reparameterize':
      result = { kind: 'curve', data: reparameterizeNurbsCurveExact(needCurve(n.input), n.domain).curve }
      break
    case 'curve_split':
      result = { kind: 'curve', data: splitNurbsCurve(needCurve(n.input), n.parameter)[n.part] }
      break
    case 'curve_bezier_span': {
      const span = decomposeNurbsCurve(needCurve(n.input))[n.index]
      if (!span) throw new Error('Bezier span index outside curve')
      result = { kind: 'curve', data: span.curve }
      break
    }
    case 'curve_edit': {
      let c = needCurve(n.input)
      for (const knot of n.insert_knots ?? []) c = insertNurbsKnot(c, knot.value, knot.count)
      if (n.degree !== undefined) c = elevateNurbsCurve(c, n.degree)
      if (n.trim) c = trimNurbsCurve(c, ...n.trim)
      if (n.reverse) c = reverseNurbsCurve(c)
      result = { kind: 'curve', data: c }
      break
    }
    case 'surface_edit': {
      let s = needSurface(n.input)
      for (const k of n.insert_knots_u ?? []) s = insertNurbsSurfaceKnot(s, 'u', k.value, k.count)
      for (const k of n.insert_knots_v ?? []) s = insertNurbsSurfaceKnot(s, 'v', k.value, k.count)
      if (n.degree_u !== undefined) s = elevateNurbsSurface(s, 'u', n.degree_u)
      if (n.degree_v !== undefined) s = elevateNurbsSurface(s, 'v', n.degree_v)
      if (n.trim) s = trimNurbsSurface(s, ...n.trim)
      if (n.reverse_u) s = reverseNurbsSurface(s, 'u')
      if (n.reverse_v) s = reverseNurbsSurface(s, 'v')
      result = { kind: 'surface', data: s }
      break
    }
    case 'iso_curve':
      result = { kind: 'curve', data: isoNurbsCurve(needSurface(n.input), n.direction, n.parameter) }
      break
    default:
      return undefined
  }
  return result
}

/** Exact knot, degree and periodic-axis edits. */
export function buildExactEdit(n: NativeNode, _key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface } = ctx
  let result: Value
  switch (n.op) {
    case 'curve_exact_insert_knot':
      result = { kind: 'curve', data: curveExactInsertKnot(needCurve(n.input), n.parameter, n.count, n.max_work) }
      break
    case 'curve_exact_remove_knot':
      result = { kind: 'curve', data: curveExactRemoveKnot(needCurve(n.input), n.parameter, n.max_work) }
      break
    case 'curve_exact_reduce_degree':
      result = { kind: 'curve', data: curveExactReduceDegree(needCurve(n.input), n.max_work) }
      break
    case 'surface_exact_insert_knot':
      result = {
        kind: 'surface',
        data: surfaceExactInsertKnot(needSurface(n.input), n.direction, n.parameter, n.count, n.max_work),
      }
      break
    case 'surface_exact_remove_knot':
      result = {
        kind: 'surface',
        data: surfaceExactRemoveKnot(needSurface(n.input), n.direction, n.parameter, n.max_work),
      }
      break
    case 'surface_exact_reduce_degree':
      result = { kind: 'surface', data: surfaceExactReduceDegree(needSurface(n.input), n.direction, n.max_work) }
      break
    case 'curve_normalize_weights':
      result = { kind: 'curve', data: curveNormalizeWeights(needCurve(n.input)) }
      break
    case 'curve_cancel_factor':
      result = { kind: 'curve', data: curveCancelFactor(needCurve(n.input), n.max_work) }
      break
    case 'surface_cancel_factor':
      result = { kind: 'surface', data: surfaceCancelFactor(needSurface(n.input), n.direction, n.max_work) }
      break
    case 'curve_exact_split':
      result = { kind: 'curve', data: curveExactSplit(needCurve(n.input), n.parameter, n.part, n.max_work) }
      break
    case 'curve_exact_restrict':
      result = { kind: 'curve', data: curveExactRestrict(needCurve(n.input), n.domain, n.max_work) }
      break
    case 'curve_exact_partition':
      result = { kind: 'curve', data: curveExactPartition(needCurve(n.input), n.cuts, n.part, n.max_work) }
      break
    case 'curve_exact_elevate':
      result = { kind: 'curve', data: curveExactElevate(needCurve(n.input), n.degree, n.max_work) }
      break
    case 'assemble_exact_periodic_surface_axis':
    case 'assemble_periodic_surface_axis_with_exact_weight_scaling':
    case 'assemble_periodic_surface_axis_with_exact_knot_union':
    case 'assemble_periodic_surface_axis_with_exact_basis_matching':
    case 'assemble_periodic_surface_axis_with_exact_degree_matching':
    case 'assemble_exact_doubly_periodic_surface':
    case 'assemble_doubly_periodic_surface_with_exact_weight_scaling': {
      const layout = 'direction' in n ? { axis: n.direction } : { columns: n.columns }
      result = {
        kind: 'surface',
        data: callGeometryRust<NurbsSurface>(n.op, {
          inputs: n.inputs.map(needSurface),
          max_work: n.max_work,
          ...layout,
        }),
      }
      break
    }
    case 'rotate_periodic_surface_at_exact_knot':
    case 'insert_and_rotate_periodic_surface_seam':
    case 'open_exact_periodic_surface_axis':
    case 'restrict_exact_periodic_surface_axis':
    case 'restrict_exact_periodic_surface_over_turns':
    case 'restrict_exact_doubly_periodic_surface':
    case 'restrict_exact_doubly_periodic_surface_over_turns':
    case 'partition_exact_periodic_surface_axis':
    case 'partition_exact_periodic_surface_over_turns':
    case 'partition_exact_doubly_periodic_surface':
    case 'partition_exact_doubly_periodic_surface_over_turns':
    case 'remove_exact_periodic_surface_knot':
    case 'simplify_exact_periodic_surface_axis':
    case 'remove_exact_periodic_surface_seam_knot':
    case 'simplify_exact_doubly_periodic_surface':
    case 'reduce_exact_periodic_surface_period':
    case 'repeat_exact_periodic_surface_period': {
      const { id: _id, op, input, ...parameters } = n
      const { direction, ...rest } = 'direction' in parameters ? parameters : { ...parameters, direction: undefined }
      const data = callGeometryRust<NurbsSurface>(op, { surface: needSurface(input), ...rest, axis: direction })
      result = { kind: 'surface', data }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Exact joins, merges and tensor splits of curves and patches. */
export function buildExactJoin(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'projective_curve_exact': {
      const source = needCurve(n.input)
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; workUsed: number }>(n.op, {
        source,
        coefficients: n.coefficients,
        max_work: n.max_work,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'projective_surface_exact': {
      const source = needSurface(n.input)
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface; workUsed: number }>(n.op, {
        source,
        coefficients: n.coefficients,
        max_work: n.max_work,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'merge_patch_strip':
    case 'merge_patch_grid':
    case 'inspect_patch_grid': {
      const { input, inputs, op, id: _id, ...settings } = n
      const surfaces = [input, ...inputs].map(needSurface)
      const { surface, ...report } = callGeometryRust<{ surface?: NurbsSurface; workUsed: number }>(op, {
        surfaces,
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface ?? surfaces[0]! }
      break
    }
    case 'split_tensor_surface':
    case 'tile_tensor_surface': {
      const { input, op, id: _id, ...settings } = n
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface; workUsed: number }>(op, {
        source: needSurface(input),
        ...settings,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'store_periodic_curve':
    case 'rotate_periodic_knot':
    case 'insert_periodic_seam':
    case 'open_periodic_curve':
    case 'trim_periodic_curve':
    case 'trim_periodic_turns':
    case 'partition_periodic_curve': {
      const { id: _id, op, input, ...parameters } = n
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; domain: number[]; workUsed: number }>(op, {
        source: needCurve(input),
        ...parameters,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'join_affine_c1':
    case 'join_affine_c2':
    case 'join_projective_c2':
    case 'join_stationary_c2':
    case 'join_mixed_degree':
    case 'compact_join_seam':
    case 'compare_parametric_seam':
    case 'compare_geometric_seam': {
      const left = needCurve(n.input)
      const { curve, ...report } = callGeometryRust<{ curve?: NurbsCurve; workUsed: number }>(n.op, {
        left,
        right: needCurve(n.target_geometry),
        max_work: n.max_work,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve ?? left }
      break
    }
    case 'join_projective_chain':
    case 'compact_projective_chain':
    case 'close_projective_chain':
    case 'merge_weighted_curves':
    case 'merge_weighted_chain': {
      const ids = n.op === 'merge_weighted_curves' ? [n.input, n.target_geometry] : [n.input, ...n.inputs]
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; domain: number[]; workUsed: number }>(n.op, {
        curves: ids.map(id => needCurve(id)),
        max_work: n.max_work,
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'merge_curve_exact': {
      const { curve, ...report } = callGeometryRust<{ curve: NurbsCurve; seam: number }>(n.op, {
        left: needCurve(n.input),
        right: needCurve(n.target_geometry),
      })
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'curve', data: curve }
      break
    }
    case 'merge_surface_exact': {
      const { surface, ...report } = callGeometryRust<{ surface: NurbsSurface; seam: number }>(n.op, {
        left: needSurface(n.input),
        right: needSurface(n.target_geometry),
        direction: n.direction,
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
