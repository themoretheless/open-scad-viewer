import { z } from 'zod/v4'
import { solidPrimitive } from './analyticSchemas'
import { data, index, maxCells, model, positive, rawModel, scalar } from './primitives'
import { surface, curve, graphOp } from './splineSchemas'

const ruledBudget = index.positive().max(100000).default(100000)
const ruledStack = z.object({
  levels: z.array(z.array(index).min(1)).min(2).max(32),
  orientation: z.union([z.literal(-1), z.literal(1)]),
  volumeCells: index.positive(),
  orderCells: index,
})
const ruledSolid = z.object({ model: rawModel, stack: ruledStack, intervals: z.array(z.tuple([index, index])) })

const uvRing = z
  .array(z.tuple([scalar, scalar]))
  .min(3)
  .max(129)
const uvPair = z.tuple([scalar, scalar])
const footprints = z
  .array(
    z.union([
      z.strictObject({
        surface: index.max(15),
        outer: uvRing,
        holes: z.array(uvRing).max(32).optional(),
      }),
      z.strictObject({ surface: index.max(15), center: uvPair, axisU: uvPair, axisV: uvPair }),
    ]),
  )
  .max(16)
  .optional()
const exactWork = index.positive().max(1000000).default(250000)
const rim = z.object({
  pcurve: curve,
  pcurves: z.array(curve).min(2).max(16),
  curves: z.array(curve).min(2).max(16),
  seam: z.boolean(),
  adjacentPanel: index.nullable(),
  ranks: z.array(index).min(2).max(16),
})
const panel = z.array(rim).min(2)
const order = z.array(z.array(index).min(1)).min(1).max(16)
const partition = z.object({
  axis: z.enum(['u', 'v']),
  orientation: z.union([z.literal(1), z.literal(-1)]),
  maps: z
    .array(
      z.object({ transpose: z.boolean(), reverseU: z.boolean(), reverseV: z.boolean(), oppositeNormals: z.boolean() }),
    )
    .min(2)
    .max(16),
  seamCount: index,
  levels: z.array(order).min(1).max(128),
  panels: z.array(panel).min(1).max(128),
  holes: z.array(z.array(panel)).min(1).max(128),
  footprints: z
    .array(z.array(index.max(15)).max(16))
    .min(1)
    .max(128),
  work: index,
})
const spans = z.array(z.tuple([index, index]))
const partitionedBody = z.object({ partition, intervals: z.array(spans).min(1).max(128), model: rawModel })
const regionRule = z.strictObject({
  operation: z.enum([
    'between',
    'betweenAbove',
    'betweenBelow',
    'clipAbove',
    'clipBelow',
    'trim',
    'union',
    'intersection',
    'difference',
    'xor',
  ]),
  first: index.max(63),
  second: index.max(63),
})
const regionInputs = z.strictObject({
  surfaces: z.array(surface).min(2).max(16),
  rules: z.array(regionRule).min(1).max(64),
  footprints,
  toleranceMm: positive.min(1e-10).max(1e-2).default(1e-6),
  maxWork: exactWork,
})
export const shellInputs = {
  brep_ruled_regions: regionInputs,
  brep_ruled_slice_regions: regionInputs.extend({ surfaces: z.array(surface).min(2).max(15), surface }),
  brep_ruled_slice: z.strictObject({ model, surface, maxWork: exactWork }),
  nurbs_ruled_partition: z.strictObject({ surfaces: z.array(surface).min(2).max(16), footprints, maxWork: exactWork }),
  brep_ruled_partition_boolean: z.strictObject({
    operands: z.array(model).min(2).max(8),
    operation: graphOp,
    maxWork: exactWork,
  }),
  nurbs_ruled_stack: z.strictObject({
    surfaces: z.array(surface).min(2).max(32),
    clearanceMm: scalar.nonnegative().default(0),
    maxCells: ruledBudget,
  }),
  brep_make_ruled_solid: z.strictObject({
    surface,
    cap: surface,
    toleranceMm: positive.min(1e-10).max(1e-2).default(1e-6),
    maxCells: ruledBudget,
  }),
  brep_ruled_boolean: z.strictObject({
    operands: z.array(model).min(2).max(16),
    operation: z.enum(['union', 'intersection', 'difference', 'xor']),
    maxCells: ruledBudget,
  }),
  brep_miter_shell: z.strictObject({
    model: z.union([model, solidPrimitive]),
    openings: z.array(index).max(4096),
    direction: z.enum(['inward', 'outward']),
    thicknessMm: positive,
    maxCells,
  }),
  nurbs_ruled_volume: z.strictObject({
    surface,
    cap: surface,
    maxCells: index.positive().max(100000).default(100000),
  }),
  brep_thicken_surface: z.strictObject({
    requireSolid: z.boolean().optional(),
    surface,
    cap: surface.nullable().default(null),
    thicknessMm: scalar
      .min(-1e6)
      .max(1e6)
      .refine(x => x !== 0),
    normalToleranceMm: positive.nullable().default(1e-6),
    toleranceMm: positive.min(1e-10).max(1e-2).default(1e-6),
    maxCells: index.positive().max(100000).default(100000),
    maxExactWork: index.positive().max(1000000).default(1000000),
  }),
}
const notes = z.array(z.string())
const interval = z.tuple([scalar, scalar])
const embedding = z.object({
  orientation: z.union([z.literal(-1), z.literal(1)]).nullable(),
  cells: index,
  unresolvedCell: z.tuple([interval, interval]).nullable(),
})
const sliceOutput = z.object({
  below: rawModel,
  above: rawModel,
  inside: rawModel,
  outside: rawModel,
  curves: z.array(curve),
  regions: z
    .array(z.enum(['interior', 'exterior', 'boundary']))
    .min(1)
    .max(128),
  partition,
})
export const shellOutputs = {
  brep_ruled_slice: sliceOutput,
  brep_ruled_slice_regions: sliceOutput,
  nurbs_ruled_partition: partition,
  brep_ruled_partition_boolean: partitionedBody,
  brep_ruled_regions: partitionedBody,
  nurbs_ruled_stack: ruledStack,
  brep_make_ruled_solid: ruledSolid,
  brep_ruled_boolean: ruledSolid,
  nurbs_ruled_volume: embedding,
  brep_miter_shell: z.object({
    model: rawModel,
    certificate: z.object({ capability: z.literal('miter-shell/1'), complete: z.literal(true), notes }),
    context: z.object({ version: index, canonical: z.string() }),
    evidenceClaimCount: index,
    audit: z.object({
      ok: z.literal(true),
      bodyCount: index,
      shellCount: index,
      selfIntersectionPairsCandidate: index,
      selfIntersectionComplete: z.boolean(),
      selfIntersectionPairsChecked: index,
      notes,
    }),
    changeSet: data,
    namingComplete: z.literal(true),
  }),
  brep_thicken_surface: z.object({
    model: rawModel.nullable(),
    stop: z.enum([
      'ConstructedSampledThickness',
      'ConstructedCertifiedNormalDisplacement',
      'ConstructedCertifiedSolid',
      'VolumeEmbeddingUnresolved',
      'VolumeOrientationMismatch',
      'NormalOffsetUnresolved',
      'NormalOffsetExceedsTolerance',
      'RegularityUnresolved',
      'SourceDegenerate',
      'OffsetDegeneracy',
      'SampledToleranceNotMet',
      'AgreementUnresolved',
    ]),
    maxSampledThicknessDeviationMm: scalar.nonnegative().nullable(),
    continuousThicknessErrorUpperMm: scalar.nonnegative().nullable(),
    roundingInclusiveThicknessCertified: z.boolean(),
    offsetFallbackReason: z.string().nullable(),
    solidGeometryCertified: z.boolean(),
    volumeEmbedding: embedding.nullable().optional(),
    regularityCells: index,
    normalCells: index,
    agreementCells: index,
    agreementComplete: z.boolean(),
  }),
}
