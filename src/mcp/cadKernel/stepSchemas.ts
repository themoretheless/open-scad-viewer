import { toleranceKinds } from '../../kernel/cadStepPmi'
import { curve, surface } from './splineSchemas'
import { z } from 'zod/v4'
import { data, index, scalar, vec3 } from './primitives'

export const exchangeText = z
  .string()
  .min(1)
  .max(4 * 1024 * 1024)
const entity = z.number().int().positive()
const kind = z.enum(['shell', 'solid', 'surface-set'])
const source = z.literal('step-ap242-tessellated')
const mesh = z.strictObject({ positions: z.array(scalar), indices: z.array(index) })
const sample = z.strictObject({
  positions: z.array(scalar).min(9).max(300000),
  indices: z.array(index).min(3).max(300000),
})
const counts = { triangleCount: index, vertexCount: index }
const face = z.object({
  entityId: entity,
  coordinatesEntityId: entity,
  geometricLink: entity.nullable(),
  name: z.string(),
  vertexStart: index,
  triangleStart: index,
  ...counts,
  normals: z.array(vec3),
})
const shell = z.object({
  shellEntityId: entity,
  sourceKind: kind,
  linkedEntityId: entity.nullable(),
  faces: z.array(face),
  name: z.string(),
  source,
  cacheKey: z.string(),
  mesh,
  ...counts,
  bounds: z.object({ min: vec3, max: vec3 }).nullable(),
  exactBrepEntityIds: z.array(entity),
  declaredTolerance: scalar.nullable(),
  drift: data,
  diagnostics: z.array(data),
})
const faceId = z.string().regex(/^f:[0-9a-f]{32}$/)
const target = { label: z.string().min(1), faceId }
const datum = z.strictObject({ ...target, label: z.string().regex(/^[A-Z0-9]{1,16}$/) })
const pmiChange = z.strictObject({
  faceId,
  kind: z.enum(toleranceKinds),
  name: z.string().max(256),
  magnitudeMm: scalar.min(0).max(1e9),
  datums: z.array(datum).max(3),
})
const dimensionChange = z.strictObject({
  kind: z.enum(['diameter', 'radius', 'distance', 'angle']),
  faceId,
  toFaceId: faceId.nullable(),
  deviations: z.tuple([scalar, scalar]).nullable(),
})
const frame = z.strictObject({ entity, anchorMm: vec3, frameOriginMm: vec3 })
const named = { entity, name: z.string(), description: z.string() }
const modifiers = z.array(z.string())
const refs = z.object({
  precedence: z.string(),
  modifiers,
  datums: z.array(
    z.object({
      label: z.string().min(1),
      faceId: faceId.nullable(),
      faceIds: z.array(faceId).optional(),
      entity,
      featureEntity: entity,
      modifiers,
    }),
  ),
})
const note = z.object({ kind: z.string(), entity: entity.nullable(), message: z.string() })
const pmi = z.object({
  schema: z.literal('open-scad-viewer.step-pmi.v1'),
  capability: z.literal('step-ap242-semantic-pmi/1'),
  shapeAspects: z.array(
    z.object({
      ...named,
      faceId: faceId.nullable(),
      candidateFaceIds: z.array(faceId),
      relatedAspects: z.array(entity),
      attributes: z
        .array(
          z.discriminatedUnion('kind', [
            z.object({ name: z.string(), kind: z.literal('text'), value: z.string() }),
            z.object({ name: z.string(), kind: z.literal('number'), value: scalar }),
            z.object({ name: z.string(), kind: z.literal('lengthMm'), value: scalar }),
          ]),
        )
        .optional(),
    }),
  ),
  shapeAspectRelationships: z.array(z.object({ ...named, related: entity, relating: entity })),
  shapeAspectToFace: z.record(z.string(), faceId),
  tolerances: z.array(
    z.object({
      ...named,
      faceId,
      faceIds: z.array(faceId).optional(),
      kind: z.enum(toleranceKinds),
      magnitude: scalar.nonnegative(),
      modifiers,
      shapeAspect: entity,
      datumReferences: z.array(refs),
    }),
  ),
  datumFeatures: z.array(
    z.object({
      ...target,
      faceIds: z.array(faceId).optional(),
      entity,
      datumEntity: entity.nullable(),
      shapeAspect: entity,
    }),
  ),
  dimensions: z
    .array(
      z.object({
        entity,
        name: z.string(),
        unit: z.enum(['mm', 'deg']),
        nominal: scalar.nullable(),
        notes: z.array(z.string()),
        lower: scalar.nullable(),
        upper: scalar.nullable(),
        fit: z.string().nullable(),
        faceIds: z.array(faceId),
        toFaceIds: z.array(faceId).nullable(),
      }),
    )
    .optional(),
  diagnostics: z.array(note),
  presentationPolylines: z.array(
    z.object({ sourceEntity: entity, semanticEntity: entity.nullable(), points: z.array(vec3), role: z.string() }),
  ),
})
const spaceCurve = curve.extend({ controlPoints: z.array(vec3).min(2).max(256) })
const splines = z.discriminatedUnion('kind', [
  z.strictObject({ kind: z.literal('curves'), curves: z.array(spaceCurve).min(1).max(256) }),
  z.strictObject({ kind: z.literal('surfaces'), surfaces: z.array(surface).min(1).max(256) }),
])
const splineReport = z.object({
  protocol: z.enum(['AP203', 'AP214', 'AP242']),
  kind: z.enum(['curves', 'surfaces']),
  count: entity.max(256),
  controlPoints: entity.max(60000),
  mmPerUnit: scalar.positive(),
  uncertaintyMm: scalar.positive().nullable(),
  solid: z.literal(false),
})
export const stepInputs = {
  nurbs_export_step_splines: z.strictObject({
    geometry: splines,
    units: z.enum(['mm', 'cm', 'm', 'in']).default('mm'),
    toleranceMm: scalar.min(1e-12).max(1).default(1e-7),
  }),
  nurbs_import_step_splines: z.strictObject({ text: exchangeText }),
  brep_step_pmi: z.strictObject({
    action: z.enum(['read', 'annotate', 'dimension', 'presentation']),
    text: exchangeText,
    tolerances: z.array(pmiChange).min(1).max(128).optional(),
    dimensions: z.array(dimensionChange).min(1).max(128).optional(),
    layouts: z.array(frame).min(1).max(2048).optional(),
    heightMm: scalar.positive().optional(),
  }),
  brep_nurbs_import_step_lod0: z.strictObject({ text: exchangeText }),
  brep_nurbs_export_step_lod0: z.strictObject({ text: exchangeText, shellEntityId: entity }),
  brep_nurbs_step_lod0_hausdorff_estimate: z.strictObject({ exactMesh: sample, lod0Mesh: sample }),
}
export const stepOutputs = {
  nurbs_export_step_splines: z.object({ text: exchangeText, report: splineReport }),
  nurbs_import_step_splines: z.object({
    geometry: splines,
    basisWindows: z.array(z.tuple([scalar, scalar, scalar, scalar])).max(256),
    report: splineReport,
  }),
  brep_step_pmi: z.object({
    text: z.string().nullable(),
    report: z.object({
      schema: z.literal('step-bound-pmi/1'),
      graphIdentity: z.string(),
      units: z.literal('mm'),
      faceIds: z.array(faceId),
      status: z.enum(['empty', 'semantic', 'presentation-only', 'unresolved']),
      pmi: pmi.nullable(),
      error: note.nullable(),
      permitsTopologyChange: z.literal(false),
    }),
  }),
  brep_nurbs_import_step_lod0: z.object({
    source,
    cacheKey: z.string(),
    cacheReady: z.literal(true),
    requiresRetessellation: z.literal(false),
    exactGeometryAuthoritative: z.literal(true),
    lod0Shells: z.array(shell),
    exactBrepEntityIds: z.array(entity),
    diagnostics: z.array(data),
    schemaDiagnostics: z.array(data),
  }),
  brep_nurbs_export_step_lod0: z.object({
    text: z.string(),
    sourceEntityId: entity,
    sourceKind: kind,
    units: z.literal('mm'),
    ...counts,
    displayOnly: z.literal(true),
  }),
  brep_nurbs_step_lod0_hausdorff_estimate: z.object({
    method: z.literal('two-sided-bvh-sampled-hausdorff-estimate'),
    samplePattern: z.literal('vertices-edge-midpoints-centroids'),
    min: scalar,
    max: scalar,
    mean: scalar,
    rms: scalar,
    sampleCount: index,
    certified: z.literal(false),
    limitation: z.string(),
  }),
}
