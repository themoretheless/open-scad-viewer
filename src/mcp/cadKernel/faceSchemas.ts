import { z } from 'zod/v4'
import { index, model, rawModel, scalar, vec2, vec3 } from './primitives'

const loop = z.array(vec2).min(3).max(2048)
export const polygon = z.strictObject({ outer: loop, holes: z.array(loop).default([]) })

export const faceInputs = {
  brep_sample_loop: z.strictObject({
    model,
    face: index,
    loopIndex: index.optional(),
    segments: index.min(1).max(64).default(8),
  }),
  brep_route_face_pairs: z.strictObject({ first: model, second: model }),
  brep_partition_face: z.strictObject({ model, face: index, regions: z.array(polygon).min(2).max(64) }),
  brep_merge_faces: z.strictObject({
    model,
    faces: z.array(index).min(2).max(64),
    mode: z.enum(['exact', 'bounded', 'grid']).default('exact'),
    maxWork: index.min(1).max(1_000_000).optional(),
    depth: index.max(3).default(1),
  }),
}

const pair = {
  first: index,
  second: index,
  carrier: z.enum(['sameNurbs', 'plane', 'sphere', 'cylinder', 'cone', 'torus']),
  deviationMm: scalar.nonnegative(),
}
const id = z.string().min(1)
const evidence = z.discriminatedUnion('kind', [
  z.object({ face: index, kind: z.literal('identical') }),
  z.object({ face: index, kind: z.literal('uv'), oppositeNormals: z.boolean() }),
  z.object({ face: index, kind: z.literal('bounded'), maxPoleDeviationMm: scalar.nonnegative() }),
])
export const faceOutputs = {
  brep_sample_loop: z.object({
    face: index,
    faceId: id,
    loopIndex: index,
    loopId: id,
    hole: z.boolean(),
    segments: index,
    sampledOnly: z.literal(true),
    maxSampleGapMm: scalar.nonnegative(),
    uses: z.array(
      z.object({
        edge: index,
        edgeId: id,
        reversed: z.boolean(),
        degenerate: z.boolean(),
        uv: z.array(vec2),
        edgePointsMm: z.array(vec3),
        liftedPointsMm: z.array(vec3),
      }),
    ),
  }),
  brep_route_face_pairs: z.object({
    coincident: z.array(z.object({ ...pair, oppositeNormals: z.boolean() })),
    nearCoincident: z.array(z.object(pair)),
    marching: z.array(z.tuple([index, index])),
    excludedByBounds: index,
  }),
  brep_partition_face: z.object({ model: rawModel, parent: id, children: z.array(id).min(2) }),
  brep_merge_faces: z.object({
    model: rawModel,
    removedEdges: z.array(id),
    merges: z.array(z.object({ parents: z.array(id).min(2), child: id })).min(1),
    proof: z.discriminatedUnion('mode', [
      z.object({ mode: z.literal('exact') }),
      z.object({
        mode: z.literal('grid'),
        grids: z
          .array(
            z.object({
              faces: z.array(index).min(2),
              dimensions: z.tuple([index.positive(), index.positive()]),
              closed: z.tuple([z.boolean(), z.boolean()]),
            }),
          )
          .min(1),
        insertedKnots: index,
        checkedSeams: index.positive(),
        maxJetGapMm: scalar.nonnegative(),
        workUsed: index.positive(),
      }),
      z.object({
        mode: z.literal('bounded'),
        depth: index,
        source: id,
        result: id,
        carriers: z.array(evidence),
        cells: index,
        replayed: z.literal(true),
      }),
    ]),
  }),
}
