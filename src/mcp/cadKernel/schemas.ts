import { exchangeText, stepInputs } from './stepSchemas'
import { featureInput } from './featureSchemas'
import { directInputs } from './directSchemas'
import { chordInput } from './chordSchemas'
import { boreInput } from './boreSchemas'
import { ridgeInput } from './ridgeSchemas'
import { shellInputs } from './shellSchemas'
import { auditInputs } from './surfaceAuditSchemas'
import { chartPath, extension, trace, splineInputs } from './splineSchemas'
import { plane, curve, surface, column, graphOperand, graphOp, graphDocument } from './splineSchemas'
import { fullRoundInput } from './fullRoundSchemas'
import { analyticCarrier, wallPrimitive, solidPrimitive, analyticShape, analyticSamples } from './analyticSchemas'
import { scalar, positive, vec2, vec3, model, rawModel, maxCells, index, placement, quantityKind } from './primitives'
import { faceInputs, polygon } from './faceSchemas'
import { healingInputs } from './healingSchemas'
import { materialInputs } from './materialSchemas'
import { z } from 'zod/v4'
const options = z
  .strictObject({
    distanceTolerance: positive.optional(),
    parameterTolerance: positive.optional(),
    maxBoxes: z.number().int().min(1).max(65536).optional(),
    maxDepth: z.number().int().min(1).max(64).optional(),
  })
  .optional()
const query = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('curve_plane'), curve, plane }),
  z.strictObject({ kind: z.literal('surface_plane'), surface, plane }),
  z.strictObject({ kind: z.literal('surface_surface'), first: surface, second: surface }),
  z.strictObject({ kind: z.literal('curve_curve'), first: curve, second: curve }),
  z.strictObject({ kind: z.literal('curve_segment'), curve, start: vec3, end: vec3 }),
  z.strictObject({ kind: z.literal('curve_surface'), curve, surface }),
  z.strictObject({ kind: z.literal('curve_ruled_surface'), curve, surface }),
  z.strictObject({
    kind: z.literal('revolution_walls'),
    first: z.union([model, wallPrimitive]),
    second: z.union([model, wallPrimitive]),
  }),
  z.strictObject({
    kind: z.enum([
      'sphere_sphere',
      'sphere_cylinder',
      'sphere_cone',
      'cone_cone',
      'cylinder_cylinder',
      'plane_sphere',
      'plane_cylinder',
      'plane_cone',
      'plane_torus',
      'sphere_torus',
      'cylinder_torus',
      'cone_torus',
      'torus_torus',
    ]),
    first: model,
    second: model,
  }),
])
const stepUnits = z.enum(['mm', 'cm', 'm', 'in']).default('mm')
const format = z.enum(['step', 'iges'])
const momentCells = z.number().int().min(1).max(100000).default(4096)
export const inputs = {
  ...splineInputs,
  nurbs_reduce_revolved_surface: z.strictObject({
    surface,
    toleranceMm: positive.default(1e-3),
    analyticToleranceMm: positive.default(1e-7),
    maxWork: index.positive().max(1000000).default(250000),
  }),
  nurbs_recognize_surface: z.strictObject({
    surface,
    toleranceMm: positive.default(1e-7),
    carrier: analyticCarrier.optional(),
  }),
  nurbs_analytic_section: z.strictObject({
    first: analyticShape,
    second: analyticShape,
    samples: analyticSamples,
    options,
  }),
  cad_parse_quantity: z.strictObject({
    text: z.string().trim().min(1).max(256),
    kind: quantityKind.default('length'),
    unit: stepUnits,
    min: scalar.optional(),
    max: scalar.optional(),
    variables: z.record(z.string().regex(/^[A-Za-z_][A-Za-z0-9_]{0,63}$/), scalar).optional(),
  }),
  ...directInputs,
  brep_feature_history: featureInput,
  ...faceInputs,
  nurbs_quadratic_contacts: z.strictObject({ surface, plane: plane.optional(), second: surface.optional(), options }),
  ...auditInputs,
  ...shellInputs,
  brep_edge_chords: chordInput,
  brep_finish_bore: boreInput,
  brep_ridge_corner: ridgeInput,
  ...stepInputs,
  ...healingInputs,
  ...materialInputs,
  brep_support_contact: z.strictObject({
    first: model,
    second: model,
    normal: vec3.optional(),
    maxWork: z.number().int().min(1).max(1_000_000).default(100000),
  }),
  nurbs_trimmed_moments: z.strictObject({
    surface,
    loops: z.array(z.array(curve).min(1).max(2048)).min(1).max(256),
    origin: vec3.default([0, 0, 0]),
    reversed: z.boolean().default(false),
    absoluteWidths: z.tuple([positive, positive, positive, positive]).default([1e-8, 1e-8, 1e-8, 1e-8]),
    maxCells: momentCells,
  }),
  brep_extract_body: z.strictObject({ model, bodyIndex: z.number().int().nonnegative() }),
  brep_mass_bounds: z.strictObject({
    model,
    relativeWidth: scalar.min(1e-12).max(1e-2).default(1e-7),
    maxCells: momentCells,
  }),
  brep_exchange_export: z.strictObject({
    model: z.union([model, solidPrimitive]),
    format,
    maxCells,
    units: z.enum(['mm', 'cm', 'm', 'in', 'ft', 'mi', 'km', 'mil', 'um', 'uin']).default('mm'),
    sharePoints: z.boolean().default(false),
  }),
  brep_exchange_import: z.strictObject({ text: exchangeText, format, maxCells }),
  brep_export_step_assembly: z.strictObject({
    definitions: z.array(model).min(1).max(256),
    occurrences: z.array(placement).min(1).max(256),
    groups: z.array(z.string().min(1)).max(256).optional(),
    parents: z.array(index.nullable()).min(1).max(256).optional(),
    colours: z
      .array(z.strictObject({ name: z.string(), rgb: z.tuple([scalar, scalar, scalar]) }).nullable())
      .min(1)
      .max(256)
      .optional(),
    units: stepUnits,
    maxCells,
  }),
  brep_import_step_assembly: z.strictObject({ text: exchangeText, maxCells }),
  brep_make_graph_solid: column,
  brep_graph_boolean: z.strictObject({ first: graphOperand, second: graphOperand, operation: graphOp }),
  brep_graph_snapshot: z.strictObject({
    action: z.enum(['capture', 'restore']),
    first: graphOperand.optional(),
    second: graphOperand.optional(),
    operation: graphOp.optional(),
    snapshot: graphDocument.optional(),
  }),
  nurbs_graph_clearance: z.strictObject({
    lower: surface,
    upper: surface,
    clearanceMm: positive,
    maxDepth: z.number().int().min(0).max(32).default(24),
    maxCells: z.number().int().min(1).max(65536).default(4096),
  }),
  nurbs_intersect: z.strictObject({ query, options }),
  nurbs_section_trace: z.strictObject({
    trace,
    action: z.enum(['evaluate', 'curve', 'curve_segments']),
    fraction: scalar.min(0).max(1).optional(),
  }),
  nurbs_extend_curve: z.strictObject({ curve, ...extension }),
  nurbs_extend_surface: z.strictObject({ surface, axis: z.enum(['u', 'v']), ...extension }),
  nurbs_graph_section: z.strictObject({
    first: surface,
    second: surface,
    toleranceMm: positive.default(1e-9),
    parameterTolerance: positive.default(1e-10),
    maxClassificationWork: z.number().int().min(1).max(4096).default(4096),
    maxCurveWork: z.number().int().min(1).max(1000000).default(1000000),
  }),
  nurbs_restrict_surface: z.strictObject({
    surface,
    domain: z.tuple([scalar, scalar, scalar, scalar]),
    toleranceMm: scalar.nonnegative().default(1e-9),
    maxExactWork: z.number().int().min(1).max(1000000).default(1000000),
  }),
  nurbs_lift_pcurve: z.strictObject({
    ...chartPath,
    maxExactWork: z.number().int().min(1).max(1000000).default(1000000),
    allowTolerance: z.boolean().default(false),
  }),
  nurbs_verify_edge: z.strictObject({
    ...chartPath,
    curve,
    sourceInterval: vec2.optional(),
    reversed: z.boolean().default(false),
  }),
  nurbs_partition_surface: z.strictObject({
    surface,
    plane,
    distanceTolerance: positive.default(1e-9),
    parameterTolerance: positive.default(1e-12),
    maxCells: z.number().int().min(1).max(100000).default(100000),
    maxExactWork: z.number().int().min(0).max(1000000).default(1000000),
  }),
  nurbs_compare_surfaces: z.strictObject({
    first: surface,
    second: surface,
    firstPoints: z.array(vec2).max(1024).default([]),
    secondPoints: z.array(vec2).max(1024).default([]),
    maxCells,
    maxExactWork: z.number().int().min(0).max(1000000).default(1000000),
  }),
  nurbs_affine_chart: z.strictObject({ surface, points: z.array(vec3).max(1024).default([]) }),
  brep_make_primitive: z.strictObject({ shape: solidPrimitive }),
  brep_full_round: fullRoundInput,
  brep_move_with_clearance: z.strictObject({
    moving: z.union([model, solidPrimitive]),
    fixed: z.union([model, solidPrimitive]),
    trajectory: z.union([
      curve.extend({
        degree: z.number().int().min(1).max(12),
        controlPoints: z.array(vec3).min(2).max(256),
        periodic: z.literal(false).optional(),
      }),
      z.array(vec3).min(2).max(256),
    ]),
    minimumMm: positive,
    maxWork: z.number().int().min(1).max(1000000).default(100000),
  }),
  brep_assemble_solids: z.strictObject({
    parts: z
      .array(z.union([model, solidPrimitive]))
      .min(2)
      .max(32),
    minimumMm: positive,
    maxWork: z.number().int().min(1).max(1000000).default(100000),
  }),
  brep_check_clearance: z.strictObject({
    first: z.union([model, solidPrimitive]),
    second: z.union([model, solidPrimitive]),
    minimumMm: positive,
    maxWork: z.number().int().min(1).max(1000000).default(100000),
  }),
  brep_solid_boolean: z.strictObject({
    first: z.union([model, solidPrimitive]),
    second: z.union([model, solidPrimitive]),
    operation: z.enum(['union', 'intersection', 'difference', 'xor']),
    maxToleranceMm: positive.optional(),
  }),
  brep_make_box: z.strictObject({ min: vec3, max: vec3 }),
  brep_make_uv_sheet: z.strictObject({
    surface,
    regions: z.array(polygon).min(1).max(682),
    reversed: z.boolean().default(false),
    toleranceMm: positive.default(1e-7),
  }),
  brep_sheet_boolean: z.strictObject({
    first: model,
    second: model,
    operation: z.enum([
      'trimSolidBySheet',
      'trimSheetBySolid',
      'subtractSheetBySolid',
      'splitSheetBySolid',
      'sheetIntersection',
      'sheetUnion',
      'sheetDifference',
    ]),
  }),
  brep_validate_continuous: z.strictObject({
    model,
    maxCells,
    massProperties: z.boolean().default(false),
    tolerance: positive.default(1e-8),
  }),
  brep_repair_surface_seams: z.strictObject({
    model: rawModel,
    extensionCapMm: positive,
    sewingToleranceMm: positive,
    maxCandidates: z.number().int().min(1).max(4096).default(32),
    samplesPerUse: z.number().int().min(8).max(256).default(33),
    maxCells,
  }),
}

export { outputs } from './outputSchemas'
