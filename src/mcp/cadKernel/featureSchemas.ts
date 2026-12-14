import { z } from 'zod/v4'
import { index, rawModel, scalar } from './primitives'
import { solidPrimitive } from './analyticSchemas'
import { boreInput, boreOutput } from './boreSchemas'
import { ridgeInput, ridgeOutput } from './ridgeSchemas'

const matrix = z.array(z.array(scalar).length(4)).length(4)
const cursor = index.max(31)
const header = { format: z.literal('brep-feature/1'), cursor, placement: matrix.optional() }
const borePlan = boreInput.omit({ model: true, step: true })
const boreStock = z.union([rawModel, solidPrimitive])
const ridgePlan = ridgeInput.shape.plan.unwrap()
const ridgeStock = ridgeInput.shape.stock
const document = z.discriminatedUnion('kind', [
  z.strictObject({
    ...header,
    kind: z.literal('bore'),
    stock: boreStock,
    revisions: z.array(borePlan).min(1).max(32),
  }),
  z.strictObject({
    ...header,
    kind: z.literal('ridge'),
    stock: ridgeStock,
    revisions: z.array(ridgePlan).min(1).max(32),
  }),
])

export const featureInput = z.strictObject({
  action: z.enum(['create', 'replay', 'verify', 'undo', 'redo', 'revise', 'checkout', 'place']),
  kind: z.enum(['ridge', 'bore']).optional(),
  stock: z.union([boreStock, ridgeStock]).optional(),
  document: document.optional(),
  current: rawModel.optional(),
  plan: z.union([borePlan, ridgePlan]).optional(),
  matrix: matrix.optional(),
  cursor: cursor.optional(),
})

export const featureOutput = z.object({
  model: rawModel,
  document,
  report: z.union([boreOutput.shape.report, ridgeOutput.shape.report.unwrap()]),
  reportFrame: z.literal('local'),
  checkedRevisions: index.min(1).max(32),
})
