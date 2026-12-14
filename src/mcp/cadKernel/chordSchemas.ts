import { z } from 'zod/v4'
import { solidPrimitive } from './analyticSchemas'
import { index, model, positive, scalar, vec3 } from './primitives'

export const chordInput = z.strictObject({
  model: z.union([model, solidPrimitive]),
  edgeToleranceMm: positive,
  segments: z.number().int().min(1).max(32).default(1),
  maxCells: z.number().int().min(1).max(1000000).default(1000000),
  parallelPairs: z.array(z.tuple([index, index])).optional(),
  includePoints: z.boolean().default(false),
})
export const chordOutput = z.strictObject({
  edgeIds: z.array(z.string().min(1)),
  divisions: z.array(z.number().int().min(1).max(512)),
  edgeBoundsMm: z.array(scalar.nonnegative()),
  requestedToleranceMm: positive,
  maximumErrorMm: scalar.nonnegative(),
  cells: z.number().int().min(1).max(1000000),
  interiorCertified: z.literal(false),
  parameters: z.array(z.array(scalar).min(2).max(513)).optional(),
  polylines: z.array(z.array(vec3).min(2).max(513)).optional(),
})
