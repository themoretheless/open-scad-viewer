import { z } from 'zod/v4'
import { scalar, positive, index, data, vec2, vec3, model, rawModel } from './primitives'

const degree = z.number().int().min(1).max(25)
const knots = z.array(scalar).min(4).max(282)
export const plane = z.strictObject({ normal: vec3, offset: scalar })
export const curve = z.strictObject({
  degree,
  knots,
  controlPoints: z.array(z.array(scalar).min(2).max(3)).min(2).max(256),
  weights: z.array(positive).min(2).max(256),
  periodic: z.boolean().optional(),
})
export const surface = z.strictObject({
  degreeU: degree,
  degreeV: degree,
  knotsU: knots,
  knotsV: knots,
  controlPoints: z.array(z.array(vec3).min(2).max(256)).min(2).max(256),
  weights: z.array(z.array(positive).min(2).max(256)).min(2).max(256),
  periodicU: z.boolean().optional(),
  periodicV: z.boolean().optional(),
})
export const column = z.strictObject({ roof: surface, floorMm: scalar, toleranceMm: positive.default(1e-7) })
export const graphOperand = z.union([column, model])
export const graphOp = z.enum(['union', 'intersection', 'difference', 'xor'])
export const graphDocument = z.strictObject({
  format: z.literal('brep-graph-boolean/1'),
  first: rawModel,
  second: rawModel,
  model: rawModel,
  operation: graphOp,
})

export const chartPath = {
  surface,
  pcurve: curve,
  toleranceMm: positive.default(1e-9),
  maxCells: z.number().int().min(1).max(100000).default(100000),
}
export const extension = {
  end: z.enum(['start', 'stop']),
  continuity: z.enum(['g1', 'g2', 'c2']).default('c2'),
  lengthMm: positive.optional(),
  targetParameter: scalar.optional(),
}
export const trace = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('line'), surface, plane, start: vec2, end: vec2 }),
  z.strictObject({ kind: z.literal('ruled'), surface, plane, uInterval: vec2 }),
  z.strictObject({ kind: z.literal('ruled_u'), surface, plane, vInterval: vec2 }),
  z.strictObject({
    kind: z.literal('pcurve'),
    surface,
    plane: plane.nullable(),
    uvCurve: curve,
    multiplicity: z.number().int().min(1).nullable().optional(),
  }),
])

const side = z.enum(['auto', 'left', 'right']).optional()
const order = z.number().int().min(0).max(16)
const patchSample = z.strictObject({ u: scalar, v: scalar, sideU: side, sideV: side })
export const derivativeInput = z.strictObject({
  query: z.discriminatedUnion('kind', [
    z.strictObject({
      kind: z.literal('curve'),
      curve,
      order,
      samples: z
        .array(z.strictObject({ u: scalar, side }))
        .min(1)
        .max(256),
    }),
    z.strictObject({ kind: z.literal('surface'), surface, order, samples: z.array(patchSample).min(1).max(256) }),
    z.strictObject({ kind: z.literal('normals'), surface, samples: z.array(patchSample).min(1).max(4096) }),
  ]),
})
export const derivativeOutput = z.object({
  result: z.discriminatedUnion('kind', [
    z.object({ kind: z.literal('curve'), values: z.array(z.array(z.union([vec2, vec3]))) }),
    z.object({ kind: z.literal('surface'), values: z.array(z.array(z.array(vec3))) }),
    z.object({ kind: z.literal('normals'), values: z.array(vec3.nullable()) }),
  ]),
})

const elementIndex = z
  .number()
  .int()
  .min(0)
  .max(255 * 255 - 1)
export const bezierInput = z.strictObject({
  query: z.discriminatedUnion('kind', [
    z.strictObject({ kind: z.literal('curve'), curve }),
    z.strictObject({ kind: z.literal('surface'), surface }),
  ]),
  offset: elementIndex.default(0),
  maxElements: z.number().int().min(1).max(256).default(32),
})
const operator = z.strictObject({
  index: elementIndex,
  span: vec2,
  first: elementIndex,
  matrix: z.array(z.array(scalar).min(2).max(26)).min(2).max(26),
})
export const bezierOutput = z.strictObject({
  geometry: z.discriminatedUnion('kind', [
    z.strictObject({ kind: z.literal('curves'), curves: z.array(curve).min(1).max(256) }),
    z.strictObject({ kind: z.literal('surfaces'), surfaces: z.array(surface).min(1).max(256) }),
  ]),
  offset: elementIndex,
  next: elementIndex.nullable(),
  total: z
    .number()
    .int()
    .min(1)
    .max(255 * 255),
  shape: z.tuple([z.number().int().min(1).max(255), z.number().int().min(1).max(255)]),
  u: z.array(operator).min(1).max(255),
  v: z.array(operator).max(255),
})

const segmentCount = z.number().int().min(1).max(128)
const segmentPair = z.tuple([segmentCount, segmentCount])
export const splineInputs = {
  nurbs_extract_bezier: bezierInput,
  nurbs_derivatives: derivativeInput,
  nurbs_patches_tessellate: z.strictObject({
    patches: z.strictObject({ patches: z.array(surface).min(1).max(2048), faceIds: z.array(index).min(1).max(2048) }),
    segments: z.union([segmentCount.max(16), segmentPair, z.literal('auto')]).default(2),
    charts: z.boolean().default(true),
  }),
}
export const splineOutputs = {
  nurbs_extract_bezier: bezierOutput,
  nurbs_derivatives: derivativeOutput,
  nurbs_patches_tessellate: z.object({
    positions: z.array(scalar),
    indices: z.array(index),
    report: data,
    faceIds: z.array(index),
    charts: z
      .array(
        z.strictObject({
          segments: segmentPair,
          flippedForClosure: z.boolean().optional(),
          indices: z.array(index),
          uv: z.array(scalar),
          seams: z.strictObject({ u: z.boolean(), v: z.boolean() }),
        }),
      )
      .optional(),
  }),
}
