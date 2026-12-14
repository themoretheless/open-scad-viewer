import { z } from 'zod/v4'
import { solidPrimitive } from './analyticSchemas'
import { index, model, positive, rawModel, scalar, vec2 } from './primitives'

const end = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('sharp') }),
  z.strictObject({ kind: z.literal('round'), radiusMm: positive }),
  z.strictObject({ kind: z.literal('chamfer'), widthMm: positive, depthMm: positive }),
  z.strictObject({ kind: z.literal('counterbore'), radiusMm: positive, depthMm: positive }),
])

export const boreInput = z.strictObject({
  model: z.union([model, solidPrimitive]),
  boreRadiusMm: positive,
  cutHeightMm: positive.optional(),
  ends: z.tuple([end, end]),
  channel: z.strictObject({ radiiMm: vec2, zMm: vec2 }).optional(),
  step: z.strictObject({ units: z.enum(['mm', 'cm', 'm', 'in']), sharePoints: z.boolean().default(true) }).optional(),
})

export const boreOutput = z.object({
  model: rawModel.nullable(),
  step: z.string().nullable(),
  metadataLoss: z.array(z.string()),
  report: z.object({
    sourceFaces: index,
    cutFaces: index,
    resultFaces: index,
    resultShells: index,
    capFaces: z.tuple([index, index]),
    wallFaces: z.array(index).min(4),
    heightMm: positive,
    exteriorRadiusLowerMm: positive,
    boreRadiusUpperMm: positive,
    radialClearanceLowerMm: positive,
    endCutMm3: vec2,
    channelVolumeMm3: scalar.nonnegative(),
  }),
})
