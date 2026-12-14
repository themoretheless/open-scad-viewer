import { z } from 'zod/v4'
import { data, index, model, rawModel, scalar } from './primitives'

const faceId = z.string().min(1).max(128)
const selected = z.tuple([faceId, faceId, faceId])
const history = z.strictObject({
  format: z.literal('exact-full-round-history/1'),
  cursor: index,
  revisions: z
    .array(z.strictObject({ edit: z.enum(['root', 'rebase-source', 'reselect']), artifact: data }))
    .min(1)
    .max(32),
})
const workLimit = index.max(32768).optional()
const material = z.strictObject({
  maxPairProjections: workLimit,
  maxAtoms: workLimit,
  maxRayCells: workLimit,
  refinements: index.max(512).optional(),
  radiusHalvings: index.max(512).optional(),
})
const budget = z
  .strictObject({
    maxBytes: index
      .min(1)
      .max(4 * 1024 * 1024)
      .optional(),
    maxRevisions: index.min(1).max(32).optional(),
    material: material.optional(),
  })
  .optional()

// Required fields vary by action. The native dispatcher rejects unused
// fields and replays all revisions before changing the cursor or geometry.
export const fullRoundInput = z.strictObject({
  action: z.enum([
    'create',
    'restore',
    'rebase-source',
    'reselect',
    'regenerate-selection',
    'undo',
    'redo',
    'branch',
    'place',
    'exchange',
  ]),
  source: model.optional(),
  faces: z.tuple([index, index, index]).optional(),
  faceIds: selected.optional(),
  history: history.optional(),
  matrix: z.array(z.array(scalar).length(4)).length(4).optional(),
  revision: index.optional(),
  maxCells: index.positive().max(1_000_000).optional(),
  budget,
})
export const fullRoundOutput = z.union([
  z.object({
    document: history,
    cursor: index,
    revisionCount: index.positive(),
    selectedSourceFaceIds: selected,
    work: z.object({ pairProjections: index, atoms: index, rayCells: index }),
  }),
  z.object({
    model: rawModel,
    sourceRepresentation: z.literal('rational-brep'),
    representation: z.literal('binary64-brep'),
    cursor: index,
    supportErrorUpperMm: scalar.nonnegative(),
    permitsTopologyChange: z.literal(false),
  }),
])
