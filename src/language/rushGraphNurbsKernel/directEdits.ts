import type { z } from 'zod/v4'
import type { directEdits } from '../rushBrepSchema'
import type { ResolvedRushGraphNurbs } from '../rushGraphNurbs'
import type { NurbsSurface } from '../../kernel/nurbsSurface'
import {
  directHistory,
  editBrepDirect,
  type DirectOperation,
  type DirectReport,
  type DirectState,
  type DirectTransition,
  type NurbsBrep,
} from '../../kernel/geometry/brep'

type Op = z.infer<(typeof directEdits)[number]>['op']
type Node = Extract<ResolvedRushGraphNurbs['nodes'][number], { op: Op }>
type Edit = Exclude<Node, { op: `brep_history_${string}` }>
type Lookup = (id: string) => NurbsSurface

/** Resolve selections on the immediate input. The native history service
 * canonicalizes all numeric selectors before recording the edit. */
function operation(n: Edit, m: NurbsBrep, surface: Lookup): DirectOperation {
  switch (n.op) {
    case 'brep_move_face':
      return { kind: 'move', face: n.face, vectorMm: n.vector_mm, scope: n.move_scope }
    case 'brep_offset_face':
      return { kind: 'offset', face: n.face, distanceMm: n.distance_mm, scope: n.offset_scope }
    case 'brep_tweak_face':
      return { kind: 'tweak', face: n.face, origin: n.origin_mm, axis: n.axis, angleDeg: n.angle_deg }
    case 'brep_delete_face':
      return { kind: 'delete', face: n.face, strategy: n.delete_strategy }
    case 'brep_reface':
      return { kind: 'reface', faceIds: n.members, join: n.fill_join }
    case 'brep_resize_round':
      return { kind: 'resize-round', faceIds: n.members, radiusMm: n.radius_mm, connected: n.connected }
    case 'brep_canonicalize':
      return {
        kind: 'canonicalize',
        toleranceMm: n.tolerance_mm,
        areaDeltaCapMm2: n.area_delta_cap_mm2,
        maxCandidates: n.max_candidates,
        maxAgreementCells: n.max_agreement_cells,
      }
    case 'brep_simplify':
      return {
        kind: 'simplify',
        planes: n.simplify_planes,
        cylinders: n.simplify_cylinders,
        cones: n.simplify_cones,
        toleranceMm: n.tolerance_mm,
        maxRelativeVolumeDelta: n.max_relative_volume_delta,
        maxReplacements: n.max_replacements,
      }
    case 'brep_snap_face':
      return { kind: 'snap', face: n.face, toleranceMm: n.tolerance_mm }
    case 'brep_rechart_face':
      return {
        kind: 'rechart',
        face: n.face,
        uRange: n.u_range,
        vRange: n.v_range,
        transpose: n.transpose_axes,
        requireExactUv: n.require_exact_uv,
      }
    case 'brep_replace_surface':
      return { kind: 'replace', face: n.face, target: { kind: 'surface', surface: surface(n.target_geometry) } }
    case 'brep_replace_support': {
      const a = n.dimensions_mm
      const face = n.face
      switch (n.support_kind) {
        case 'sphere':
          return { kind: 'replace', face, target: { kind: 'sphere', radiusMm: a[0]! } }
        case 'torus':
          return { kind: 'replace', face, target: { kind: 'torus', majorMm: a[0]!, minorMm: a[1]! } }
        case 'tube':
          return { kind: 'replace', face, target: { kind: 'tube', outerMm: a[0]!, innerMm: a[1]! } }
        case 'frustum':
          return { kind: 'replace', face, target: { kind: 'frustum', radiiMm: [a[0]!, a[1]!] } }
        case 'cap':
          return { kind: 'replace', face, target: { kind: 'cap', pointMm: [a[0]!, a[1]!, a[2]!] } }
      }
      throw Error('Invalid replacement support.')
    }
    case 'brep_recognize_features':
      return { kind: 'recognize' }
    case 'brep_defeature':
      return {
        kind: 'defeature',
        holes: n.remove_holes,
        pockets: n.remove_pockets,
        fillets: n.remove_fillets,
        dryRun: n.dry_run,
      }
    case 'brep_remove_feature':
      return {
        kind: 'remove',
        feature: n.feature_kind,
        faceIds: n.members.map(ref => {
          if (typeof ref === 'string') return ref
          const id = m.topologyIds?.faces[ref]
          if (!id) throw Error('Feature member does not identify a current face.')
          return id
        }),
      }
    case 'brep_split_face':
      return { kind: 'split-face', face: n.face, vertices: n.vertices }
    case 'brep_merge_grid':
      return { kind: 'merge-grid', faceIds: n.members }
    case 'brep_join_faces':
      return { kind: 'join-faces', edge: n.edge }
    case 'brep_split_edge':
      return { kind: 'split-edge', edge: n.edge, parameter: n.curve_parameter }
    case 'brep_join_edges':
      return { kind: 'join-edges', edge: n.edge, vertex: n.vertex }
    case 'brep_lighten':
      return {
        kind: 'lighten',
        pattern: n.pattern,
        axis: n.cut_axis,
        cellMm: n.cell_mm,
        ribMm: n.rib_mm,
        rimMm: n.rim_mm,
        bottomMm: n.bottom_mm,
        topMm: n.top_mm,
        lineWidthMm: n.line_width_mm,
        perimeters: n.perimeters,
        seed: n.seed,
        jitter: n.jitter,
      }
    case 'brep_blend_edges':
      return {
        kind: 'blend',
        edges: n.finishes.map(row =>
          row[0] === 'round'
            ? { kind: row[0], edge: row[1], radiiMm: row[2] }
            : { kind: row[0], edge: row[1], face: row[2], firstMm: row[3], otherMm: row[4] },
        ),
      }
    case 'brep_round_edge':
      return { kind: 'fillet', edge: n.edge, radiusMm: n.radius_mm }
    case 'brep_bevel_edge':
      return { kind: 'chamfer', edge: n.edge, distanceMm: n.distance_mm }
  }
}

function transition(
  n: Extract<Node, { step_index: number } | { cursor: number }>,
  state: DirectState,
): DirectTransition {
  if (n.op === 'brep_history_checkout') return { action: 'checkout', cursor: n.cursor }
  const id = state.steps[n.step_index]?.id
  if (!id) throw Error('No direct edit at this revision and step index.')
  switch (n.op) {
    case 'brep_history_suppress':
      return { action: 'commit', change: { type: 'suppress', id, suppressed: n.suppressed } }
    case 'brep_history_remove':
      return { action: 'commit', change: { type: 'remove', id } }
    case 'brep_history_move':
      return { action: 'commit', change: { type: 'reorder', id, index: n.new_index } }
  }
}

/** Immutable per-node history makes two branches from the same stock
 * independent. Analysis and preview commands leave the cursor unchanged. */
export function createDirectEdits(body: (id: string) => NurbsBrep, surface: Lookup) {
  const states = new Map<string, DirectState>()
  function remember(id: string, state: DirectState, report?: DirectReport) {
    states.set(id, state)
    const { cursor, events } = state.document
    const steps = state.steps.map(({ id, dependsOn, suppressed, dangling, allowed }) => ({
      id,
      dependsOn,
      suppressed,
      dangling,
      allowed,
    }))
    return {
      model: state.model,
      report: { ...report, history: { cursor, revisions: events.length, steps, resultHash: state.resultHash } },
    }
  }
  function run(n: Node): { model: NurbsBrep; report: object } {
    const current = body(n.input)
    const state = states.get(n.input)
    if (n.op === 'brep_history_start') return remember(n.id, directHistory({ action: 'create', model: current }))
    if ('step_index' in n || 'cursor' in n) {
      if (!state) throw Error('Start the direct edit chain with brep_history_start().')
      return remember(n.id, directHistory({ document: state.document, current, ...transition(n, state) }))
    }
    const edit = operation(n, current, surface)
    if (!state) return editBrepDirect(current, edit)
    if (edit.kind === 'recognize' || (edit.kind === 'defeature' && edit.dryRun)) {
      const { report } = editBrepDirect(current, edit)
      return remember(n.id, state, report)
    }
    const next = directHistory({
      action: 'commit',
      document: state.document,
      current,
      change: { type: 'append', id: n.id, edit },
    })
    return remember(n.id, next, next.steps.at(-1)?.report ?? undefined)
  }
  return { run, document: (id: string) => states.get(id)?.document }
}
