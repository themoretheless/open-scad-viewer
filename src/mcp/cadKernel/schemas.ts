import { exchangeText, stepInputs, stepOutputs } from './stepSchemas'
import { featureInput, featureOutput } from './featureSchemas'
import { directInputs, directOutputs } from './directSchemas'
import { chordInput, chordOutput } from './chordSchemas'
import { boreInput, boreOutput } from './boreSchemas'
import { ridgeInput, ridgeOutput } from './ridgeSchemas'
import { shellInputs, shellOutputs } from './shellSchemas'
import { auditInputs, auditOutputs } from './surfaceAuditSchemas'
import { chartPath, extension, trace, splineInputs, splineOutputs } from './splineSchemas'
import { plane, curve, surface, column, graphOperand, graphOp, graphDocument } from './splineSchemas'
import { fullRoundInput, fullRoundOutput } from './fullRoundSchemas'
import {
  analyticCarrier,
  wallPrimitive,
  solidPrimitive,
  analyticShape,
  analyticOutput,
  analyticSamples,
} from './analyticSchemas'
import { scalar, positive, vec2, vec3, model, rawModel, maxCells, index, data } from './primitives'
import { faceInputs, faceOutputs, polygon } from './faceSchemas'
import { healingInputs, healingOutputs } from './healingSchemas'
import { subdivisionInputs, subdivisionOutputs } from './subdivisionSchemas'
import { materialInputs, materialOutputs } from './materialSchemas'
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
const row = z.tuple([scalar, scalar, scalar, scalar])
const placement = z.strictObject({
  definition: z.number().int().min(0).max(255),
  transform: z.tuple([row, row, row, row]),
})
const stepUnits = z.enum(['mm', 'cm', 'm', 'in']).default('mm')
const format = z.enum(['step', 'iges'])
const momentCells = z.number().int().min(1).max(100000).default(4096)
const quantityKind = z.enum(['length', 'angle', 'scalar'])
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
  ...subdivisionInputs,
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
    maxCells: z.number().int().min(1).max(400000).default(4096),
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
  brep_turn_with_clearance: z.strictObject({
    moving: z.union([model, solidPrimitive]),
    fixed: z.union([model, solidPrimitive]),
    originMm: vec3.default([0, 0, 0]),
    axis: vec3,
    angleDeg: z.number().min(-3600).max(3600),
    shiftMm: vec3.default([0, 0, 0]),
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

const modelResult = z.object({ model: rawModel })
const growth = { stable: z.boolean(), extrapolationGrowth: scalar, requestedContinuity: z.string() }
const sign = z.number().int().min(-1).max(1)
const partitionAxis = z.object({
  bands: z.array(z.object({ range: vec2, sign })),
  roots: z.array(
    z.object({
      parameter: scalar,
      bounds: vec2,
      orders: z.array(z.number().int().positive().nullable()),
      displacementBoundMm: scalar.nonnegative(),
    }),
  ),
})
const graphErrors = {
  worldErrorMm: scalar.nonnegative(),
  uvError: vec2,
  liftErrorMm: vec2,
}
const trimRepairs = z.array(
  z.object({
    entity: index.positive(),
    curve: index.positive().nullable(),
    action: z.enum([
      'affinePullback',
      'joinSeamPolylines',
      'relocateSeamU',
      'relocateSeamV',
      'splitDegeneratePole',
      'rebuildPCurve',
      'coneApex',
      'sphereVertexLoop',
      'ringVertexLoop',
      'spherePole',
      'alignAnalyticSeam',
      'ellipticCylinderSection',
      'splinePole',
      'capPole',
      'bandSeam',
      'refitEdge',
      'refitVertex',
      'turnBound',
    ]),
    chartOrigin: scalar.nullable(),
    agreementCells: index,
  }),
)
const exchangeReport = z.looseObject({
  trimRepairs,
  protocol: z.enum(['AP203', 'AP214', 'AP242']).optional(),
  metadataLoss: z.array(z.string()).optional(),
  identity: z.object({
    preserved: z.boolean(),
    source: z.string(),
    preservedCount: index,
    createdCount: index,
    lostCount: index,
  }),
})
const bound = z.object({ lower: scalar, upper: scalar })
const boundRow = z.tuple([bound, bound, bound])
const momentsCost = { withinTolerance: z.boolean(), cells: index, strips: index, exactWork: index }
const supportFeature = z.object({ kind: z.enum(['vertex', 'edge', 'face']), index })
const supportOrder = index.positive().nullable()
const solidClearance = z.object({
  status: z.enum(['clear', 'vertexBelowMinimum', 'inconclusive', 'workLimit']),
  method: z.enum(['controlBox', 'projection', 'ringEnvelope', 'radialEnvelope', 'none']),
  minimumMm: positive,
  lowerMm: scalar.nonnegative(),
  vertexPair: z.tuple([index, index]).nullable(),
  vertexUpperMm: scalar.nonnegative().nullable(),
  workUsed: index,
  ringCells: index,
  radialCells: index,
  inputSelfIntersectionComplete: z.tuple([z.boolean(), z.boolean()]),
})

export const outputs = {
  ...splineOutputs,
  nurbs_reduce_revolved_surface: z.object({
    surface,
    carrier: analyticCarrier,
    deviationUpperMm: scalar.nonnegative(),
    analyticResidualMm: scalar.nonnegative(),
    axialDirection: z.enum(['u', 'v']),
    removedPoles: index,
  }),
  nurbs_recognize_surface: z.object({
    carrier: analyticCarrier.nullable(),
    distanceUpperMm: scalar.nonnegative().nullable(),
    toleranceMm: positive,
    withinTolerance: z.boolean(),
    permitsTopologyChange: z.literal(false),
  }),
  nurbs_analytic_section: analyticOutput,
  ...directOutputs,
  brep_feature_history: featureOutput,
  ...faceOutputs,
  ...auditOutputs,
  ...shellOutputs,
  brep_edge_chords: chordOutput,
  brep_finish_bore: boreOutput,
  brep_ridge_corner: ridgeOutput,
  ...stepOutputs,
  ...healingOutputs,
  ...subdivisionOutputs,
  ...materialOutputs,
  cad_parse_quantity: z.object({
    value: scalar,
    kind: quantityKind,
    unit: z.enum(['mm', 'deg']).nullable(),
    displayValue: z.string(),
    displayUnit: z.enum(['mm', 'cm', 'm', 'in', 'deg']).nullable(),
  }),
  brep_support_contact: z.object({
    classification: z.enum(['separated', 'pointContact', 'curveContact', 'mixedContact']),
    normal: vec3,
    gapLowerMm: scalar.nonnegative(),
    work: index,
    components: z.array(
      z.object({
        kind: z.enum(['point', 'curve']),
        point: vec3,
        curve: curve.nullable(),
        orders: z.tuple([supportOrder, supportOrder]),
        multiplicity: index.positive(),
        source: z.tuple([supportFeature, supportFeature]),
        roundingUpperMm: scalar.nonnegative(),
      }),
    ),
    permitsTopologyChange: z.literal(false),
  }),
  nurbs_trimmed_moments: z.object({
    origin: vec3,
    areaMm2: vec2,
    signedVolumeFluxMm3: vec2,
    firstMomentFluxMm4: z.tuple([vec2, vec2, vec2]),
    secondMomentFluxMm5: z.tuple([vec2, vec2, vec2, vec2, vec2, vec2]),
    ...momentsCost,
  }),
  brep_extract_body: modelResult,
  brep_mass_bounds: z.object({
    surfaceAreaMm2: bound,
    signedVolumeMm3: bound,
    centroid: boundRow,
    inertiaMm5: z.tuple([boundRow, boundRow, boundRow]),
    scaleMm: positive,
    audit: data,
    joints: index,
    widestJointMm: z.number().nonnegative(),
    ...momentsCost,
  }),
  brep_exchange_export: z.object({ text: z.string(), report: exchangeReport, validation: data }),
  brep_exchange_import: z.object({ model: rawModel, report: exchangeReport, validation: data }),
  brep_export_step_assembly: z.object({ text: z.string(), definitionCount: index, occurrenceCount: index }),
  brep_import_step_assembly: z.object({
    trimRepairs,
    definitions: z.array(rawModel),
    occurrences: z.array(placement),
    validation: z.array(data),
  }),
  brep_make_graph_solid: modelResult,
  brep_graph_boolean: modelResult,
  brep_graph_snapshot: z.object({ snapshot: graphDocument }),
  nurbs_graph_clearance: z.object({ minimumMm: positive, cells: index, coversLowerDomain: z.literal(true) }),
  nurbs_graph_section: z.object({
    kind: z.enum([
      'empty',
      'closedEllipse',
      'openConic',
      'isolatedTangentPoint',
      'isolatedBoundaryPoint',
      'transverseLine',
      'tangentDoubleLine',
      'crossingLines',
      'parallelLineFactors',
      'coincidentPatch',
    ]),
    coversBothDomains: z.boolean(),
    vertices: z.array(z.object({ point: vec3, uv: z.tuple([vec2, vec2]), singular: z.boolean(), ...graphErrors })),
    edges: z.array(
      z.object({
        vertices: z.tuple([index, index]),
        multiplicity: index.positive(),
        curve,
        pcurves: z.tuple([curve, curve]),
        ...graphErrors,
      }),
    ),
    branches: z.array(z.object({ edges: z.array(index), closed: z.boolean() })),
    classificationWork: index,
    curveWork: index,
    permitsTopologyChange: z.literal(false),
  }),
  nurbs_restrict_surface: z.object({
    surface,
    domain: z.tuple([scalar, scalar, scalar, scalar]),
    deviationUpperMm: scalar.nonnegative(),
    exactWork: index,
    exact: z.boolean(),
  }),
  nurbs_lift_pcurve: z.object({
    status: z.enum(['exact', 'withinTolerance', 'unproven']),
    sourceDomain: vec2,
    pieces: z.array(curve),
    cells: z.number().int(),
    exactWork: z.number().int(),
  }),
  nurbs_verify_edge: z.object({
    status: z.enum(['withinTolerance', 'mismatch', 'unproven']),
    sourceInterval: vec2,
    witnessFraction: scalar.nullable(),
    witnessDistanceMm: vec2.nullable(),
    cells: z.number().int(),
  }),
  nurbs_partition_surface: z.object({
    pivotSign: sign,
    u: partitionAxis,
    v: partitionAxis,
    cells: z.number().int(),
    exactWork: z.number().int(),
    permitsTopologyChange: z.literal(false),
  }),
  nurbs_intersect: z.object({
    components: z.array(data),
    unresolved: z.array(data),
    coverage: z.enum(['complete', 'numerically_resolved', 'incomplete']),
    evidence: z.string(),
    boxesVisited: scalar,
    bernsteinExcluded: scalar,
    permitsTopologyChange: z.literal(false),
  }),
  nurbs_section_trace: z.object({
    value: z.union([curve, z.array(curve), z.object({ uv: vec2, point: vec3, planeResidual: scalar })]),
  }),
  nurbs_extend_curve: z.object({ curve, domain: vec2, ...growth }),
  nurbs_extend_surface: z.object({ surface, domain: z.array(scalar), ...growth }),
  nurbs_compare_surfaces: z.object({
    status: z.enum(['certified', 'unproven']),
    mapping: z
      .object({ transpose: z.boolean(), reverseU: z.boolean(), reverseV: z.boolean(), oppositeNormals: z.boolean() })
      .nullable(),
    firstToSecond: z.array(vec2),
    secondToFirst: z.array(vec2),
    cells: z.number().int(),
    exactWork: z.number().int(),
  }),
  nurbs_affine_chart: z.object({
    plane,
    domain: z.array(scalar),
    projections: z.array(z.object({ uv: vec2, point: vec3, inside: z.boolean(), onPlane: z.boolean() })),
  }),
  brep_make_primitive: modelResult,
  brep_full_round: fullRoundOutput,
  brep_check_clearance: solidClearance,
  brep_move_with_clearance: z.object({
    model: rawModel.nullable(),
    report: z.object({
      status: solidClearance.shape.status,
      minimumMm: positive,
      lowerMm: scalar.nonnegative().nullable(),
      domain: vec2,
      certifiedUntil: scalar.nullable(),
      translationMm: vec3,
      placementErrorMm: scalar.nonnegative(),
      intervals: z.array(solidClearance.extend({ span: index, parameter: vec2, vertexParameter: scalar.nullable() })),
      cells: index,
      workUsed: index,
      inputSelfIntersectionComplete: z.tuple([z.boolean(), z.boolean()]),
    }),
  }),
  brep_turn_with_clearance: z.object({
    model: rawModel.nullable(),
    report: z.object({
      status: solidClearance.shape.status,
      minimumMm: positive,
      lowerMm: scalar.nonnegative().nullable(),
      certifiedUntilDeg: scalar.nullable(),
      placementErrorMm: scalar.nonnegative(),
      intervals: z.array(solidClearance.extend({ degrees: vec2, reachMm: scalar.nonnegative() })),
      cells: index,
      workUsed: index,
      inputSelfIntersectionComplete: z.tuple([z.boolean(), z.boolean()]),
    }),
  }),
  brep_assemble_solids: z.object({
    model: rawModel.nullable(),
    report: z.object({
      status: solidClearance.shape.status,
      minimumMm: positive,
      lowerMm: scalar.nonnegative().nullable(),
      workUsed: index,
      pairCount: index,
      blockingPair: z.tuple([index, index]).nullable(),
      pairs: z.array(solidClearance.extend({ parts: z.tuple([index, index]) })),
      remaps: z.array(z.array(z.object({ from: z.string(), to: z.string() }))),
      inputSelfIntersectionComplete: z.array(z.boolean()),
    }),
  }),
  brep_solid_boolean: modelResult,
  brep_make_box: modelResult,
  brep_make_uv_sheet: modelResult,
  brep_sheet_boolean: z.union([modelResult, z.object({ inside: rawModel, outside: rawModel, curves: z.array(curve) })]),
  brep_validate_continuous: z.object({ report: data, massProperties: data.optional() }),
  brep_repair_surface_seams: z.object({ model: rawModel, report: data }),
}
