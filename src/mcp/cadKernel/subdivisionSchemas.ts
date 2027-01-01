import { z } from 'zod/v4'
import { data, index, positive, rawModel, scalar, vec3 } from './primitives'

export const subdivisionInputs = {
  subdivision_to_brep: z.strictObject({
    cage: z.strictObject({
      vertices: z.array(vec3).min(3).max(4096),
      faces: z.array(z.array(index).min(3).max(64)).min(1).max(12000),
    }),
    sharpDegrees: scalar.min(0).max(180).default(180),
    sharpEdges: z
      .array(z.tuple([index, index]))
      .max(8192)
      .default([]),
    sharpCorners: z.array(index).max(4096).default([]),
    maxDeviationMm: positive.default(0.01),
  }),
}
export const subdivisionOutputs = {
  subdivision_to_brep: z.object({
    model: rawModel,
    sourceFaces: z.array(index),
    sharpEdges: index,
    accuracy: data,
  }),
}
