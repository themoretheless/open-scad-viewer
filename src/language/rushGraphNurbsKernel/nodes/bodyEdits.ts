import { callGeometryRust } from '../../../kernel/geometry/kernel'
import { fullRoundMesh, prepareExactFullRoundDisplay } from '../../../kernel/geometry/brepExactDisplay'
import type { Value } from '../../rushGraphNurbsKernel'
import type { NurbsBrep } from '../../../kernel/geometry/brep'
import { normalizePolygonMesh } from '../../../kernel/geometry/polygon'
import { retainedEdit } from '../retainedEdits'
import type { NativeNode, ResolverContext } from '../resolverContext'

/** Sewing, thickening and compression of patch shells. */
export function buildPatchShell(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { needCurve, needSurface, needBrep, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'inspect_patch_closure': {
      const { op, id: _id, input, inputs, ...options } = n
      const model = needBrep(input)
      const report = callGeometryRust<object>(op, { models: [model, ...inputs.map(needBrep)], ...options })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'sew_periodic_source_face': {
      const { op, id: _id, input, loops, ...options } = n
      const surface = needSurface(input)
      const report = callGeometryRust<object>(op, {
        surface,
        loops: loops.map(wire => wire.map(needCurve)),
        ...options,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'surface', data: surface }
      break
    }
    case 'assemble_owned_trimmed_shell': {
      const { op, id: _id, input, ...options } = n
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep | null; closure: string }>(op, {
        model: needBrep(input),
        ...options,
      })
      if (!model) throw new Error('Could not admit the authored trimmed shell: ' + JSON.stringify(report))
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'thicken_nurbs_patch': {
      const { op, id: _id, input, ...options } = n
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep | null; stop: string }>(op, {
        surface: needSurface(input),
        ...options,
      })
      constructionReports[key] = { measurement: { operation: op, report } }
      if (!model) throw new Error('NURBS patch thickening unresolved: ' + report.stop)
      result = { kind: 'brep', data: model }
      break
    }
    case 'inspect_shell_orientation': {
      const { op, id: _id, input, ...options } = n
      const model = needBrep(input)
      const report = callGeometryRust<object>(op, { model, ...options })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'compress_brep_faces':
    case 'compress_brep_edge': {
      const { id: _id, input, op, ...args } = n
      const { model, ...report } = callGeometryRust<{ model: NurbsBrep }>(op, { ...args, model: needBrep(input) })
      constructionReports[key] = { measurement: { operation: op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    default:
      return undefined
  }
  return result
}

/** Direct edits, Boolean operations and blends of B-rep bodies. */
export function buildBrepEdit(n: NativeNode, key: string, ctx: ResolverContext): Value | undefined {
  const { nodes, needCurve, needSurface, needBrep, editDirect, constructionReports } = ctx
  let result: Value
  switch (n.op) {
    case 'brep_move_face':
    case 'brep_offset_face':
    case 'brep_replace_support':
    case 'brep_rechart_face':
    case 'brep_replace_surface':
    case 'brep_tweak_face':
    case 'brep_delete_face':
    case 'brep_canonicalize':
    case 'brep_simplify':
    case 'brep_snap_face':
    case 'brep_recognize_features':
    case 'brep_remove_feature':
    case 'brep_defeature':
    case 'brep_split_face':
    case 'brep_merge_grid':
    case 'brep_join_faces':
    case 'brep_split_edge':
    case 'brep_join_edges':
    case 'brep_lighten':
    case 'brep_blend_edges':
    case 'brep_round_edge':
    case 'brep_bevel_edge':
    case 'brep_history_start':
    case 'brep_history_checkout':
    case 'brep_history_suppress':
    case 'brep_history_move':
    case 'brep_history_remove': {
      const { model, report } = editDirect.run(n)
      constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'brep_move_with_clearance':
    case 'brep_assemble_solids':
    case 'brep_require_clearance':
    case 'brep_boolean':
    case 'brep_chamfer':
    case 'brep_fillet':
    case 'brep_ruled_solid':
    case 'brep_ruled_boolean':
    case 'brep_ruled_slice':
    case 'brep_ruled_between':
    case 'brep_ruled_trim':
    case 'brep_ruled_ellipse':
    case 'brep_graph_column':
    case 'brep_ridge_corner':
    case 'brep_finish_bore':
    case 'brep_miter_shell':
    case 'brep_thicken_surface': {
      const { model, report } = retainedEdit(n, needBrep, needSurface, nodes, needCurve)
      if (report) constructionReports[key] = { measurement: { operation: n.op, report } }
      result = { kind: 'brep', data: model }
      break
    }
    case 'brep_full_round_exact': {
      // Rust constructs and proves the exact body; only its display mesh enters the graph.
      const artifact = callGeometryRust<Readonly<Record<string, unknown>>>('cad_full_round_exact', {
        source: needBrep(n.input),
        faces: n.faces,
      })
      const display = prepareExactFullRoundDisplay(artifact, n.segments)
      result = {
        kind: 'mesh',
        data: normalizePolygonMesh({
          ...fullRoundMesh(display),
          report: display.report,
          faceIds: display.faceIds,
          topologyFaceIds: display.topologyFaceIds,
        }),
      }
      break
    }
    default:
      return undefined
  }
  return result
}
