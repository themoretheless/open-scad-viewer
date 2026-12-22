import { stepOutputs } from './stepSchemas'
import { featureOutput } from './featureSchemas'
import { directOutputs } from './directSchemas'
import { chordOutput } from './chordSchemas'
import { boreOutput } from './boreSchemas'
import { ridgeOutput } from './ridgeSchemas'
import { shellOutputs } from './shellSchemas'
import { auditOutputs } from './surfaceAuditSchemas'
import { splineOutputs } from './splineSchemas'
import { plane, curve, surface, graphDocument } from './splineSchemas'
import { fullRoundOutput } from './fullRoundSchemas'
import { analyticCarrier, analyticOutput } from './analyticSchemas'
import { scalar, positive, vec2, vec3, rawModel, index, data, placement, quantityKind } from './primitives'
import { faceOutputs } from './faceSchemas'
import { healingOutputs } from './healingSchemas'
import { materialOutputs } from './materialSchemas'
import { z } from 'zod/v4'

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
      'spherePole',
      'alignAnalyticSeam',
      'ellipticCylinderSection',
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
