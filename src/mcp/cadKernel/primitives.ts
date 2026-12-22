import { z } from 'zod/v4'
import { brepSourceInputSchema } from '../brepInputHelper'

export const scalar = z.number().finite()
export const positive = scalar.positive()
export const vec2 = z.tuple([scalar, scalar])
export const vec3 = z.tuple([scalar, scalar, scalar])
export const rawModel = z.looseObject({
  vertices: z.array(z.unknown()),
  edges: z.array(z.unknown()),
  loops: z.array(z.unknown()),
  faces: z.array(z.unknown()),
  shells: z.array(z.unknown()),
  bodies: z.array(z.unknown()),
})
export const model = z.union([rawModel, brepSourceInputSchema])
export const maxCells = z.number().int().min(1).max(1000000).default(100000)
export const index = z.number().int().nonnegative()
export const data = z.record(z.string(), z.unknown())

const row = z.tuple([scalar, scalar, scalar, scalar])
/** Rigid placement of one exchange part. */
export const placement = z.strictObject({
  definition: z.number().int().min(0).max(255),
  transform: z.tuple([row, row, row, row]),
})
export const quantityKind = z.enum(['length', 'angle', 'scalar'])
