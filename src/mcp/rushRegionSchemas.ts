import { z } from 'zod/v4'

export const DEFAULT_REGION_LIMIT = 40
export const MAX_REGION_LIMIT = 512
export const MAX_HIGHLIGHTS = 32
export const regionIdSchema = z
  .string()
  .regex(/^\d{1,4}:[fe][1-9]\d{0,6}$/)
  .describe('Face or edge of a mesh, such as 0:f3 or 0:e12, taken from faces and edges of an earlier rush_report')

const pointSchema = z.array(z.number()).length(3)
const faceShapeSchema = z.discriminatedUnion('kind', [
  z.object({ kind: z.literal('plane'), normal: pointSchema }),
  z.object({
    kind: z.literal('cylinder'),
    origin: pointSchema,
    axis: pointSchema,
    radius_mm: z.number(),
    length_mm: z.number(),
    sweep_degrees: z.number(),
    inner: z.boolean(),
  }),
  z.object({
    kind: z.literal('cone'),
    apex: pointSchema,
    axis: pointSchema,
    half_angle_degrees: z.number(),
    radii_mm: z.array(z.number()).length(2),
    sweep_degrees: z.number(),
    inner: z.boolean(),
  }),
  z.object({ kind: z.literal('sphere'), center: pointSchema, radius_mm: z.number(), inner: z.boolean() }),
  z.object({ kind: z.literal('curved') }),
])
const edgeLineSchema = z.discriminatedUnion('kind', [
  z.object({ kind: z.literal('straight') }),
  z.object({
    kind: z.literal('arc'),
    center: pointSchema,
    axis: pointSchema,
    radius_mm: z.number(),
    sweep_degrees: z.number(),
  }),
  z.object({ kind: z.literal('curve') }),
])
const kernelFace = {
  shape: faceShapeSchema,
  area_mm2: z.number(),
  center: pointSchema,
  min: pointSchema,
  max: pointSchema,
  triangles: z.number().int().nonnegative(),
}
const kernelEdge = {
  bend: z.enum(['convex', 'concave', 'smooth', 'border', 'crossing']),
  angle_degrees: z.number(),
  length_mm: z.number(),
  closed: z.boolean(),
  line: edgeLineSchema,
  min: pointSchema,
  max: pointSchema,
}
export const reportedFaceSchema = z.object({ id: z.string(), node_ids: z.array(z.string()), ...kernelFace })
export const reportedEdgeSchema = z.object({ id: z.string(), faces: z.array(z.string()).length(2), ...kernelEdge })
export type ReportedFace = z.infer<typeof reportedFaceSchema>
export type ReportedEdge = z.infer<typeof reportedEdgeSchema>
