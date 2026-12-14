import { z } from 'zod/v4'
import { index, maxCells, model, positive, rawModel, scalar, vec2, vec3 } from './primitives'

const admission = { model, toleranceUv: positive.default(1e-8) }
const query = { ...admission, maxCells, maxDomainCells: z.number().int().min(1).max(8_000_000).default(1_000_000) }
export const materialInputs = {
  brep_qualify_closed: z.strictObject(admission),
  brep_rebuild_material: z.strictObject(admission),
  brep_classify_point: z.strictObject({
    ...query,
    point: vec3,
    directions: z
      .array(vec3)
      .min(1)
      .max(16)
      .default([
        [1, 0.317, 0.173],
        [0.173, 1, 0.317],
        [0.317, 0.173, 1],
      ]),
  }),
  brep_ray_material: z.strictObject({ ...query, origin: vec3, direction: vec3, endParameter: scalar.nonnegative() }),
}
const report = z.object({
  proven: z.boolean(),
  boundaryProven: z.boolean(),
  allEdgeLiftsExact: z.boolean(),
  allJoinsExact: z.boolean(),
  exactWork: index,
  trimRegionsValid: z.boolean(),
  selfIntersectionsExcluded: z.boolean(),
  rolesConsistent: z.boolean().nullable(),
  parents: z.array(index.nullable()).nullable(),
  orientations: z.array(
    z.object({ shell: index, expectedOutward: z.boolean(), outward: z.boolean().nullable(), attempts: index }),
  ),
  orientationCells: index,
  orientationDomainCells: index,
})
export const materialOutputs = {
  brep_qualify_closed: z.object({ report }),
  brep_rebuild_material: z.object({ model: rawModel, report, flippedShells: z.array(index), attempts: index }),
  brep_classify_point: z.object({
    location: z.enum(['inside', 'outside', 'unresolved']),
    cells: index,
    domainCells: index,
    attempts: index,
  }),
  brep_ray_material: z.object({ intervals: z.array(z.tuple([vec2, vec2])), segmentLengthMm: vec2 }),
}
