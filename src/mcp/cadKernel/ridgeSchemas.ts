import { z } from 'zod/v4'
import { index, model, positive, rawModel, scalar, vec2, vec3 } from './primitives'

const action = z.enum(['stock', 'round', 'verify'])
const stock = z.strictObject({
  apex: vec3,
  rim: z.array(vec3).min(3).max(16),
  baseZMm: scalar,
  toleranceMm: positive.min(1e-9).max(1e-3),
})
const plan = z.strictObject({
  radiiMm: z.array(positive).min(3).max(16),
  transitionMm: z.tuple([positive, positive]),
  crownRadiusMm: positive.optional(),
  trimToWalls: z.boolean().optional(),
})
// The native operation requires plan for round and verify, and model only
// for verify. Keep an object root so clients can generate named parameters.
export const ridgeInput = z.strictObject({
  action,
  stock,
  source: model.optional(),
  plan: plan.optional(),
  model: rawModel.optional(),
})
const report = z.object({
  roofFaces: index.positive(),
  smoothEdges: z.array(index),
  interactingFaces: z.array(index),
  clippedEnds: z.array(index),
  centreMm: vec3,
  cornerRadiusMm: positive,
  arms: z
    .array(z.object({ requestedRadiusMm: positive, radiusIntervalMm: vec2, chartPoint: vec2, face: index }))
    .min(3)
    .max(16),
  maxPositionGapMm: scalar.nonnegative(),
  maxGradientGap: scalar.nonnegative(),
  maxHessianGapPerMm: scalar.nonnegative(),
  materialAllowanceMm: scalar.nonnegative(),
  minimumHeightMm: positive,
  volumeMm3: positive,
  originalVolumeMm3: positive,
})
export const ridgeOutput = z.object({
  schema: z.literal('brep-ridge-corner/1'),
  action,
  model: rawModel,
  report: report.nullable(),
})
