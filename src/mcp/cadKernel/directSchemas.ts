import { z } from 'zod/v4'
import { data, index, model, positive, rawModel, scalar, vec2, vec3 } from './primitives'
import { gearPrimitive, solidPrimitive } from './analyticSchemas'
import { surface } from './splineSchemas'

const address = z.string().regex(/^f:[0-9a-f]{32}$/)
const face = z.union([index, address])
const edge = z.union([index, z.string().regex(/^e:[0-9a-f]{32}$/)])
const vertex = z.union([index, z.string().regex(/^v:[0-9a-f]{32}$/)])
const feature = z.enum(['fillet', 'hole', 'pocket'])
const primitive = z.union([solidPrimitive, z.strictObject({ kind: z.literal('block'), min: vec3, max: vec3 })])
const stock = z.union([model, primitive])
const target = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('cap'), pointMm: vec3 }),
  z.strictObject({ kind: z.literal('sphere'), radiusMm: positive }),
  z.strictObject({ kind: z.literal('frustum'), radiiMm: vec2 }),
  z.strictObject({ kind: z.literal('tube'), outerMm: positive, innerMm: positive }),
  z.strictObject({ kind: z.literal('torus'), majorMm: positive, minorMm: positive }),
  z.strictObject({ kind: z.literal('surface'), surface }),
])
const coefficients = z.array(positive).min(1).max(8)
const prismFinish = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('round'), edge, radiiMm: coefficients }),
  z.strictObject({ kind: z.enum(['chamfer', 'g2', 'g3']), edge, face, firstMm: coefficients, otherMm: coefficients }),
])
const edit = z.discriminatedUnion('kind', [
  z
    .strictObject({
      kind: z.literal('tooth'),
      gear: gearPrimitive,
      sector: index.max(255),
      flank: z.union([z.literal(0), z.literal(1)]),
      pole: index.min(1).max(254),
      offsetMm: vec2,
      preserveTangents: z.boolean(),
    })
    .refine(
      v => v.sector < v.gear.teeth && (!v.preserveTangents || v.pole > 1) && v.offsetMm.some(x => x !== 0),
      'Choose an existing sector, an interior control and a nonzero offset',
    ),
  z.strictObject({
    kind: z.literal('lighten'),
    pattern: z.enum(['web', 'grid', 'honeycomb', 'isogrid', 'triangles']),
    axis: z.enum(['x', 'y', 'z']),
    cellMm: positive,
    ribMm: positive,
    rimMm: scalar.nonnegative(),
    topMm: scalar.nonnegative(),
    bottomMm: scalar.nonnegative(),
    lineWidthMm: positive,
    perimeters: z.int().min(1).max(8),
    seed: z.int(),
    jitter: scalar.min(0).max(1),
  }),
  z.strictObject({
    kind: z.literal('hole'),
    face,
    centerMm: vec3,
    diameterMm: positive,
    through: z.boolean(),
    depthMm: positive,
    head: z.enum(['none', 'counterbore', 'countersink']),
    headDiameterMm: positive,
    headDepthMm: positive,
    headAngleDeg: scalar.min(30).max(150),
    pointAngleDeg: scalar.min(30).max(180),
    thread: z
      .strictObject({
        form: z.enum(['designation', 'modeled']),
        diameterMm: positive,
        pitchMm: positive,
        left: z.boolean(),
        starts: z.number().int().min(1).max(8).optional(),
        depthMm: positive.nullable(),
        runOutMm: positive.optional(),
      })
      .optional(),
  }),
  z.strictObject({
    kind: z.literal('boss-thread'),
    face,
    form: z.enum(['designation', 'modeled']).optional(),
    pitchMm: positive,
    left: z.boolean(),
    starts: z.number().int().min(1).max(8),
    lengthMm: positive,
    chamferMm: positive.optional(),
    runOutMm: positive.optional(),
  }),
  z.strictObject({ kind: z.literal('blend'), edges: z.array(prismFinish).min(1).max(128) }),
  z.strictObject({ kind: z.literal('recognize') }),
  z.strictObject({
    kind: z.literal('defeature'),
    holes: z.boolean(),
    pockets: z.boolean(),
    fillets: z.boolean(),
    dryRun: z.boolean(),
  }),
  z.strictObject({ kind: z.literal('remove'), feature, faceIds: z.array(address).min(1).max(4096) }),
  z.strictObject({ kind: z.literal('split-face'), face, vertices: z.array(vertex).min(2).max(32) }),
  z.strictObject({ kind: z.literal('join-faces'), edge }),
  z.strictObject({ kind: z.literal('merge-grid'), faceIds: z.array(face).min(2).max(64) }),
  z.strictObject({
    kind: z.literal('reface'),
    faceIds: z.array(face).min(1).max(64),
    join: z.enum(['best', 'smooth', 'sharp']).default('best'),
  }),
  z.strictObject({
    kind: z.literal('resize-round'),
    faceIds: z.array(face).min(1).max(64),
    radiusMm: scalar.min(0).max(1e6),
    connected: z.boolean().default(true),
  }),
  z.strictObject({ kind: z.literal('split-edge'), edge, parameter: scalar }),
  z.strictObject({ kind: z.literal('join-edges'), edge, vertex }),
  z.strictObject({ kind: z.literal('fillet'), edge, radiusMm: positive }),
  z.strictObject({ kind: z.literal('chamfer'), edge, distanceMm: positive }),
  z.strictObject({
    kind: z.literal('offset'),
    face,
    distanceMm: scalar,
    scope: z.enum(['strict', 'local', 'carrier']),
  }),
  z.strictObject({ kind: z.literal('move'), face, vectorMm: vec3, scope: z.enum(['plane', 'carrier']) }),
  z.strictObject({
    kind: z.literal('rechart'),
    face,
    uRange: vec2,
    vRange: vec2,
    transpose: z.boolean().default(false),
    requireExactUv: z.boolean().default(true),
  }),
  z.strictObject({ kind: z.literal('replace'), face, target }),
  z.strictObject({ kind: z.literal('tweak'), face, origin: vec3, axis: vec3, angleDeg: scalar }),
  z.strictObject({
    kind: z.literal('canonicalize'),
    toleranceMm: positive.default(1e-3),
    areaDeltaCapMm2: scalar.nonnegative().default(1e-6),
    maxCandidates: z.number().int().min(1).max(4096).default(64),
    maxAgreementCells: z.number().int().min(1).max(100000).default(100000),
  }),
  z.strictObject({ kind: z.literal('snap'), face, toleranceMm: positive }),
  z.strictObject({
    kind: z.literal('simplify'),
    planes: z.boolean().default(true),
    cylinders: z.boolean().default(true),
    cones: z.boolean().default(true),
    toleranceMm: positive.default(1e-3),
    maxRelativeVolumeDelta: scalar.nonnegative().default(1e-6),
    maxReplacements: index.max(64).default(64),
  }),
  z.strictObject({ kind: z.literal('delete'), face, strategy: z.enum(['auto', 'cap', 'patch', 'extend']) }),
])
const id = z.string().regex(/^[a-zA-Z0-9_.-]{1,64}$/)
const hash = z.string().regex(/^[0-9a-f]{64}$/)
const dependsOn = z.array(id).max(64)
const change = z.discriminatedUnion('type', [
  z.strictObject({ type: z.literal('append'), id, edit, dependsOn: dependsOn.optional() }),
  z.strictObject({ type: z.literal('revise'), id, edit }),
  z.strictObject({ type: z.literal('reorder'), id, index }),
  z.strictObject({ type: z.literal('suppress'), id, suppressed: z.boolean() }),
  z.strictObject({ type: z.literal('remove'), id }),
])
const matrix = z.array(z.array(z.number().finite()).length(4)).length(4)
const localStock = z.union([rawModel, primitive])
const document = z.strictObject({
  format: z.literal('direct-brep/1'),
  cursor: index.max(64),
  root: hash,
  source: z.union([localStock, z.strictObject({ kind: z.literal('placed'), matrix, stock: localStock })]),
  events: z.array(z.strictObject({ change, digest: hash, resultHash: hash })).max(64),
})
const report = z.looseObject({
  sourceFaces: index,
  resultFaces: index,
  closed: z.boolean(),
  features: z
    .array(z.object({ kind: feature, faces: z.array(index), faceIds: z.array(address), size: data }))
    .optional(),
  removedFeatures: z.array(z.object({ kind: feature, faceIds: z.array(address), size: data })).optional(),
  volumeBeforeMm3: scalar.optional(),
  volumeAfterMm3: scalar.optional(),
})
export const directInputs = {
  brep_direct_edit: z.strictObject({ model: stock, edit }),
  brep_direct_history: z.strictObject({
    action: z.enum(['create', 'commit', 'replay', 'undo', 'redo', 'checkout', 'place']),
    model: stock.optional(),
    matrix: matrix.optional(),
    document: document.optional(),
    current: rawModel.optional(),
    change: change.optional(),
    cursor: index.max(64).optional(),
  }),
}
export const directOutputs = {
  brep_direct_edit: z.object({ model: rawModel, edit, report }),
  brep_direct_history: z.object({
    model: rawModel,
    document,
    resultHash: hash,
    steps: z
      .array(
        z.object({
          id,
          edit,
          dependsOn,
          suppressed: z.boolean(),
          dangling: z.boolean(),
          allowed: z.tuple([index, index]),
          report: report.nullable(),
        }),
      )
      .max(64),
  }),
}
