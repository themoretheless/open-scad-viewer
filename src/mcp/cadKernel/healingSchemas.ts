import { z } from 'zod/v4'
import { scalar, positive, vec2, vec3, model, rawModel, maxCells, index, data } from './primitives'
const defectInput = { model: rawModel, maxCells, maxDefects: z.number().int().min(1).max(4096).default(4096) }
const edgeChain = { dropped: index, links: z.array(index).min(1).max(16) }
const names = z.string().min(1)
const sewStage = z.object({
  stage: names,
  fixed: index,
  skipped: index,
  remaining: index,
  skippedDetails: z.array(data),
})
const validated = { model: rawModel, validation: data }

export const healingInputs = {
  brep_sheet_compound: z.strictObject({ definitions: z.array(model).min(1).max(256), maxCells }),
  brep_free_edges: z.strictObject({ model, maxCells }),
  brep_split_edge: z.strictObject({ model, edge: index, parameter: scalar, maxCells }),
  brep_sew_free_edges: z.strictObject({
    model,
    userCapMm: positive,
    cumulativeCapMm: scalar.nonnegative(),
    maxCandidates: z.number().int().min(1).max(4096).default(64),
    maxPairChecks: z.number().int().min(1).max(10_000_000).default(1_000_000),
    requireClosed: z.boolean().default(false),
    chain: z.strictObject(edgeChain).optional(),
    maxCells,
  }),
  brep_close_gaps: z.strictObject({
    model,
    maxGapMm: positive,
    maxMoveMm: positive,
    maxPairChecks: z.number().int().min(1).max(10_000_000).default(1_000_000),
    maxCells,
  }),
  brep_fill_holes: z.strictObject({
    model,
    edges: z.array(index).min(1).max(4096).optional(),
    join: z.enum(['best', 'smooth', 'sharp']).default('best'),
    maxCells,
  }),
  brep_verify_sewn_chain: z.strictObject({
    first: model,
    second: model,
    ...edgeChain,
    cuts: z.array(scalar).max(15),
    maxCells,
  }),
  brep_check_faces: z.strictObject({ model, work: z.number().int().min(100).max(1_000_000).default(5_000) }),
  brep_inspect_defects: z.strictObject(defectInput),
  brep_sew: z.strictObject({
    ...defectInput,
    userCapMm: positive,
    cumulativeCapMm: positive,
    maxCandidates: z.number().int().min(1).max(4096).default(64),
  }),
}

export const healingOutputs = {
  brep_sheet_compound: z.object({ ...validated, remaps: z.array(z.array(z.object({ from: names, to: names }))) }),
  brep_free_edges: z.object({
    validation: data,
    edges: z.array(z.object({ index, id: names, vertices: z.tuple([index, index]), domain: vec2 })),
  }),
  brep_split_edge: z.object({
    ...validated,
    stage: sewStage,
    parentId: names,
    children: z.tuple([index, index]),
    vertex: index,
    childIds: z.tuple([names, names]),
    vertexId: names,
  }),
  brep_sew_free_edges: z.object({
    ...validated,
    stage: sewStage,
    records: z.array(
      z.object({
        dropped: names,
        kept: z.array(names),
        cuts: z.array(scalar),
        mergedVertices: z.array(z.object({ removed: names, kept: names, upperMm: scalar.nonnegative() })),
        cells: index,
        toleranceMm: positive,
        curveUpperMm: scalar.nonnegative(),
      }),
    ),
    closed: z.boolean(),
    freeEdges: z.array(index),
    inputHash: names,
    outputHash: names,
    pairChecks: index,
    attempts: index,
    cumulativeUpperMm: scalar.nonnegative(),
  }),
  brep_close_gaps: z.object({
    ...validated,
    closed: z.boolean(),
    freeEdges: z.array(index),
    met: z.array(z.object({ edges: z.tuple([names, names]), gapMm: scalar.nonnegative() })),
    skipped: z.array(z.object({ edges: z.tuple([names, names]), gapMm: scalar.nonnegative(), reason: z.string() })),
    splitEdges: index,
    sewnEdges: index,
    movedMm: scalar.nonnegative(),
    solid: z.boolean(),
    notSolid: z.string().nullable(),
  }),
  brep_fill_holes: z.object({
    ...validated,
    closed: z.boolean(),
    freeEdges: z.array(index),
    filled: z.array(
      z.object({
        faceId: names,
        sides: index,
        smooth: z.boolean(),
        offMm: scalar.nonnegative(),
        angleDeg: scalar.nonnegative().nullable(),
      }),
    ),
    skipped: z.array(z.object({ edges: z.array(names), reason: z.string() })),
    toleranceMm: positive,
    solid: z.boolean(),
    notSolid: z.string().nullable(),
  }),
  brep_check_faces: z.object({
    meetings: z.array(z.object({ faces: z.tuple([index, index]), point: vec3, how: z.enum(['through', 'lying']) })),
    checkedPairs: index,
    undecided: z.array(z.tuple([index, index])),
    audit: z.string().nullable(),
  }),
  brep_verify_sewn_chain: z.object({ verified: z.literal(true), validation: data }),
  brep_inspect_defects: z.object({
    report: z.object({
      schema: z.literal('brep-defect-report'),
      version: index,
      complete: z.boolean(),
      cells: index,
      unchecked: z.array(z.string()),
      defects: z.array(
        z.object({
          kind: z.string(),
          severity: z.enum(['warning', 'error']),
          entities: z.array(z.string()),
          measured: scalar.nullable(),
        }),
      ),
    }),
  }),
  brep_sew: z.object({
    model: rawModel,
    complete: z.boolean(),
    changed: z.boolean(),
    inputToleranceMm: positive,
    outputToleranceMm: positive,
    measuredOutputMm: scalar.nonnegative(),
    report: z.looseObject({
      status: z.enum(['complete', 'rolledBack']),
      inputHash: z.string(),
      outputHash: z.string(),
      displacement: z.array(data),
      sewnEdges: z.array(z.string()),
      cumulativeDisplacementMm: scalar.nonnegative(),
      unresolvedDefects: z.array(data),
      refusalReasons: z.array(data),
    }),
  }),
}
