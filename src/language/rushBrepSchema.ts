import { z } from 'zod/v4'
export const id = z.string().regex(/^[A-Za-z][A-Za-z0-9_]{0,31}$/)
export const number = z.number().finite().min(-1e6).max(1e6)
export const scalar = z.union([number, z.object({ param: id }).strict()])
const finiteVector = z.tuple([z.number(), z.number(), z.number()])
/** Edge query evaluated against the input B-rep: every given filter must match. */
const brepFaceQuery = z
  .object({
    normal: finiteVector.optional(),
    angle_tolerance: z.number().min(0).max(90).default(1),
    type: z.enum(['planar', 'curved']).optional(),
    min_area: z.number().min(0).optional(),
    max_area: z.number().min(0).optional(),
  })
  .strict()
const brepEdgeQuery = z
  .object({
    direction: finiteVector.optional(),
    angle_tolerance: z.number().min(0).max(90).default(1),
    min_length: z.number().min(0).optional(),
    max_length: z.number().min(0).optional(),
    convexity: z.enum(['convex', 'concave', 'smooth']).optional(),
    face: brepFaceQuery.optional(),
  })
  .strict()
const brepEdgeSelection = z.union([z.array(z.number().int().min(0)).min(1).max(256), brepEdgeQuery])

const work = z.number().int().positive().max(100000).default(100000)
const tolerance = scalar.default(1e-6)
const endKind = z.enum(['sharp', 'round', 'chamfer', 'counterbore'])
const ridgePoint = z.tuple([scalar, scalar, scalar])
const selectorIndex = z.number().int().min(0).max(0xffffffff)
const face = z.union([selectorIndex, z.string().regex(/^f:[0-9a-f]{32}$/)])
const edge = z.union([selectorIndex, z.string().regex(/^e:[0-9a-f]{32}$/)])
const vertex = z.union([selectorIndex, z.string().regex(/^v:[0-9a-f]{32}$/)])
const historyIndex = z.number().int().min(0).max(63)
const finishLaw = z.array(scalar).min(1).max(8)
const finishProfile = z.union([
  z.tuple([z.literal('round'), edge, finishLaw]),
  z.tuple([z.enum(['chamfer', 'g2', 'g3']), edge, face, finishLaw, finishLaw]),
])
export const directEdits = [
  z.strictObject({
    id,
    op: z.literal('brep_lighten'),
    input: id,
    pattern: z.enum(['grid', 'triangles', 'web', 'isogrid', 'honeycomb']),
    cut_axis: z.enum(['x', 'y', 'z']),
    cell_mm: scalar,
    rib_mm: scalar,
    rim_mm: scalar,
    bottom_mm: scalar,
    top_mm: scalar,
    line_width_mm: scalar,
    perimeters: z.number().int().min(1).max(8),
    seed: z.number().int().min(-Number.MAX_SAFE_INTEGER).max(Number.MAX_SAFE_INTEGER),
    jitter: z.number().min(0).max(1),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_blend_edges'),
    input: id,
    finishes: z.array(finishProfile).min(1).max(128),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_move_face'),
    input: id,
    face,
    vector_mm: ridgePoint,
    move_scope: z.enum(['plane', 'carrier']).default('plane'),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_offset_face'),
    input: id,
    face,
    distance_mm: scalar,
    offset_scope: z.enum(['strict', 'local', 'carrier']).default('strict'),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_replace_support'),
    input: id,
    face,
    support_kind: z.enum(['cap', 'sphere', 'frustum', 'torus', 'tube']),
    dimensions_mm: z.array(scalar).min(1).max(3),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_rechart_face'),
    input: id,
    face,
    u_range: z.tuple([scalar, scalar]),
    v_range: z.tuple([scalar, scalar]),
    transpose_axes: z.boolean().default(false),
    require_exact_uv: z.boolean().default(true),
  }),
  z.strictObject({ id, op: z.literal('brep_replace_surface'), input: id, face, target_geometry: id }),
  z.strictObject({
    id,
    op: z.literal('brep_tweak_face'),
    input: id,
    face,
    origin_mm: ridgePoint,
    axis: ridgePoint,
    angle_deg: scalar,
  }),
  z.strictObject({
    id,
    op: z.literal('brep_delete_face'),
    input: id,
    face,
    delete_strategy: z.enum(['auto', 'cap', 'extend', 'patch']).default('auto'),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_reface'),
    input: id,
    members: z.array(face).min(1).max(64),
    fill_join: z.enum(['best', 'smooth', 'sharp']).default('best'),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_resize_round'),
    input: id,
    members: z.array(face).min(1).max(64),
    radius_mm: scalar,
    connected: z.boolean().default(true),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_canonicalize'),
    input: id,
    tolerance_mm: scalar.default(1e-3),
    area_delta_cap_mm2: scalar.default(1e-6),
    max_candidates: z.number().int().min(1).max(4096).default(64),
    max_agreement_cells: z.number().int().min(1).max(100000).default(100000),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_simplify'),
    input: id,
    tolerance_mm: scalar.default(1e-3),
    max_relative_volume_delta: scalar.default(1e-6),
    simplify_planes: z.boolean().default(true),
    simplify_cylinders: z.boolean().default(true),
    simplify_cones: z.boolean().default(true),
    max_replacements: z.number().int().min(0).max(64).default(64),
  }),
  z.strictObject({ id, op: z.literal('brep_snap_face'), input: id, face, tolerance_mm: tolerance }),
  z.strictObject({ id, op: z.literal('brep_recognize_features'), input: id }),
  z.strictObject({
    id,
    op: z.literal('brep_remove_feature'),
    input: id,
    feature_kind: z.enum(['fillet', 'pocket', 'hole']),
    members: z.array(face).min(1).max(4096),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_defeature'),
    input: id,
    remove_holes: z.boolean(),
    remove_pockets: z.boolean(),
    remove_fillets: z.boolean(),
    dry_run: z.boolean().default(false),
  }),
  z.strictObject({ id, op: z.literal('brep_split_face'), input: id, face, vertices: z.array(vertex).min(2).max(32) }),
  z.strictObject({ id, op: z.literal('brep_merge_grid'), input: id, members: z.array(face).min(2).max(64) }),
  z.strictObject({ id, op: z.literal('brep_join_faces'), input: id, edge }),
  z.strictObject({ id, op: z.literal('brep_split_edge'), input: id, edge, curve_parameter: scalar }),
  z.strictObject({ id, op: z.literal('brep_join_edges'), input: id, edge, vertex }),
  z.strictObject({ id, op: z.literal('brep_round_edge'), input: id, edge, radius_mm: scalar }),
  z.strictObject({ id, op: z.literal('brep_bevel_edge'), input: id, edge, distance_mm: scalar }),
  z.strictObject({ id, op: z.literal('brep_history_start'), input: id }),
  z.strictObject({ id, op: z.literal('brep_history_checkout'), input: id, cursor: z.number().int().min(0).max(64) }),
  z.strictObject({
    id,
    op: z.literal('brep_history_suppress'),
    input: id,
    step_index: historyIndex,
    suppressed: z.boolean(),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_history_move'),
    input: id,
    step_index: historyIndex,
    new_index: historyIndex,
  }),
  z.strictObject({ id, op: z.literal('brep_history_remove'), input: id, step_index: historyIndex }),
] as const

const uvRing = z
  .array(z.tuple([scalar, scalar]))
  .min(3)
  .max(129)
export const brepEdits = [
  ...directEdits,
  z.strictObject({
    id,
    op: z.literal('brep_ridge_corner'),
    apex: ridgePoint,
    rim: z.array(ridgePoint).min(3).max(16),
    base_z_mm: scalar,
    radii_mm: z.array(scalar).min(3).max(16),
    transition_mm: z.tuple([scalar, scalar]),
    crown_radius_mm: scalar.optional(),
    trim_to_walls: z.boolean().default(false),
    tolerance_mm: scalar.default(1e-7),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_finish_bore'),
    input: id,
    bore_radius_mm: scalar,
    bottom_end: endKind,
    bottom_sizes_mm: z.array(scalar).max(2),
    top_end: endKind,
    top_sizes_mm: z.array(scalar).max(2),
    channel_mm: z.tuple([scalar, scalar, scalar, scalar]).optional(),
    cut_height_mm: scalar.optional(),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_ruled_ellipse'),
    inputs: z.tuple([id, id]),
    center_uv: z.tuple([scalar, scalar]),
    axis_u_uv: z.tuple([scalar, scalar]),
    axis_v_uv: z.tuple([scalar, scalar]),
    part: z.enum(['keep', 'remove']),
    max_work: z.number().int().positive().max(1000000).default(250000),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_ruled_trim'),
    inputs: z.tuple([id, id]),
    outer: uvRing,
    holes: z.array(uvRing).max(32).default([]),
    part: z.enum(['keep', 'remove']),
    max_work: z.number().int().positive().max(1000000).default(250000),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_ruled_between'),
    inputs: z.tuple([id, id]),
    side: z.enum(['both', 'above', 'below']),
    tolerance_mm: tolerance,
    max_work: z.number().int().positive().max(1000000).default(250000),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_ruled_slice'),
    inputs: z.tuple([id, id]),
    part: z.enum(['below', 'above', 'inside', 'outside']),
    max_work: z.number().int().positive().max(1000000).default(250000),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_ruled_solid'),
    inputs: z.tuple([id, id]),
    tolerance_mm: tolerance,
    max_cells: work,
  }),
  z.strictObject({
    id,
    op: z.literal('brep_ruled_boolean'),
    inputs: z.array(id).min(2).max(16),
    operation: z.enum(['union', 'intersection', 'difference', 'xor']),
    max_cells: work,
  }),
  z.strictObject({ id, op: z.literal('brep_graph_column'), input: id, floor_mm: scalar, tolerance_mm: tolerance }),
  z.strictObject({
    id,
    op: z.literal('brep_miter_shell'),
    input: id,
    openings: z.array(z.number().int().min(0).max(0xffffffff)).max(4096),
    thickness_mm: scalar,
    shell_direction: z.enum(['inward', 'outward']).default('inward'),
    max_cells: z.number().int().positive().max(1000000).default(100000),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_thicken_surface'),
    input: id,
    thickness_mm: scalar,
    normal_tolerance_mm: tolerance,
    tolerance_mm: tolerance,
    max_cells: work,
  }),
  z.strictObject({
    id,
    op: z.literal('brep_move_with_clearance'),
    inputs: z.tuple([id, id, id]),
    minimum_mm: scalar,
    max_work: z.number().int().min(1).max(1000000).default(100000),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_turn_with_clearance'),
    inputs: z.tuple([id, id]),
    origin_mm: ridgePoint.default([0, 0, 0]),
    axis: ridgePoint.default([0, 0, 1]),
    shift_mm: ridgePoint.default([0, 0, 0]),
    angle_deg: scalar,
    minimum_mm: scalar,
    max_work: z.number().int().min(1).max(1000000).default(100000),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_assemble_solids'),
    inputs: z.array(id).min(2).max(32),
    minimum_mm: scalar,
    max_work: z.number().int().min(1).max(1000000).default(100000),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_require_clearance'),
    inputs: z.tuple([id, id]),
    minimum_mm: scalar,
    max_work: z.number().int().min(1).max(1000000).default(100000),
  }),
  z.strictObject({
    id,
    op: z.literal('brep_measure_distance'),
    inputs: z.tuple([id, id]),
    tolerance_mm: scalar.default(0.001),
    max_cells: z.number().int().min(1).max(1000000).default(100000),
  }),
  z
    .object({
      id,
      op: z.literal('brep_boolean'),
      inputs: z.tuple([id, id]),
      operation: z.enum(['union', 'intersection', 'difference', 'xor']),
    })
    .strict(),
  z.object({ id, op: z.literal('brep_chamfer'), input: id, edges: brepEdgeSelection, size: scalar }).strict(),
  z
    .object({
      id,
      op: z.literal('brep_fillet'),
      input: id,
      edges: brepEdgeSelection,
      radius: scalar,
      end_radius: scalar.optional(),
      segments: z.number().int().min(2).max(32).default(12),
    })
    .strict(),
  z.strictObject({
    id,
    op: z.literal('brep_smooth_edge'),
    input: id,
    edges: brepEdgeSelection,
    setback: scalar,
    end_setback: scalar.optional(),
  }),
  z
    .object({
      id,
      op: z.literal('brep_full_round_exact'),
      input: id,
      faces: z.tuple([
        z.number().int().min(0).max(0xffffffff),
        z.number().int().min(0).max(0xffffffff),
        z.number().int().min(0).max(0xffffffff),
      ]),
      segments: z.number().int().min(1).max(32).default(4),
    })
    .strict(),
  z
    .object({
      id,
      op: z.literal('brep_tessellate'),
      edge_tolerance_mm: scalar.optional(),
      input: id,
      segments: z.number().int().min(1).max(32).default(4),
    })
    .strict(),
] as const
