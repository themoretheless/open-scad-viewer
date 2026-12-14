import { z } from 'zod/v4'
import { index, positive, scalar, vec2, vec3 } from './primitives'
import { surface, curve } from './splineSchemas'

const axis = z.union([z.literal(0), z.literal(1)])
const parameter = scalar.gt(0).lt(1)
const budget = index.positive().max(100000)
const maxSpans = budget.default(10000)
export const auditInputs = {
  nurbs_normal_margin: z.strictObject({ surface, maxCells: budget.default(10000) }),
  nurbs_surface_self_intersection_audit: z.strictObject({ surface, maxSpans }),
  nurbs_surface_iso_self_intersection_audit: z.strictObject({
    surface,
    axis,
    parameter,
    tolerance: positive.default(1e-8),
    maxSpans,
  }),
}
const exact = z.strictObject({ numerator: z.string(), denominator: z.string() })
const pair = z.tuple([vec2, vec2])
const exactUv = z.tuple([exact, exact])
const crossing = {
  parameterBoxes: z.tuple([pair, pair]),
  positionBounds: z.tuple([vec2, vec2, vec2]),
}
const evidence = {
  witnessCoordinates: z.literal('normalized-original-active-domain'),
  allContactBranchesEnumerated: z.literal(false),
  maxSpans: budget,
  presenceProven: z.boolean(),
}
const quadraticContact = {
  multiplicity: z.number().int().min(1).max(24),
  uvErrorUpper: scalar.nonnegative(),
  imageErrorUpper: scalar.nonnegative(),
}
const quadraticSection = z.discriminatedUnion('status', [
  z.strictObject({ status: z.literal('unresolved'), permitsTopologyChange: z.literal(false) }),
  z.strictObject({
    status: z.literal('resolved'),
    permitsTopologyChange: z.literal(false),
    axis: z.enum(['u', 'v', 'mixed']),
    boxesVisited: index.positive().max(65536),
    points: z.array(z.strictObject({ ...quadraticContact, first: vec2, second: vec2.nullable(), sample: vec3 })),
    branches: z.array(
      z.strictObject({
        ...quadraticContact,
        axis: z.enum(['u', 'v']).optional(),
        first: curve,
        second: curve.nullable(),
      }),
    ),
  }),
])

export const auditOutputs = {
  nurbs_quadratic_contacts: quadraticSection,
  nurbs_normal_margin: z.strictObject({
    schema: z.literal('nurbs-normal-margin/1'),
    status: z.enum(['regular', 'regular-away-from-poles', 'unresolved']),
    cells: index,
    maxCells: budget,
    collapsed: z.tuple([z.boolean(), z.boolean(), z.boolean(), z.boolean()]),
    lowerBound: scalar.nonnegative().nullable(),
    reducedLowerBound: positive.nullable(),
    permitsTopologyChange: z.literal(false),
  }),
  nurbs_surface_self_intersection_audit: z.object({
    ...evidence,
    schema: z.literal('nurbs-surface-self-intersection/1'),
    status: z.enum(['absent', 'present', 'unresolved']),
    absenceProven: z.boolean(),
    witness: pair.nullable(),
    exactWitness: z.tuple([exactUv, exactUv]).nullable(),
    certifiedCrossing: z
      .object({
        ...crossing,
        method: z.enum(['original-planar-krawczyk', 'original-curve-surface-krawczyk']),
        cells: index,
      })
      .nullable(),
    reflectedAxis: axis.nullable(),
    injectivity: z.object({ proven: z.boolean(), spans: index, reason: z.string() }),
    probeSearch: z.object({
      attempts: z.array(
        z.object({
          kind: z.enum(['planar-iso', 'curve-surface-forward', 'curve-surface-reverse']),
          axis,
          parameter,
          chargedCells: index,
          isoCoverageComplete: z.boolean(),
          refusal: z.string().nullable(),
        }),
      ),
      chargedCells: index,
      budgetExhausted: z.boolean(),
      surfaceCoverageComplete: z.literal(false),
    }),
  }),
  nurbs_surface_iso_self_intersection_audit: z.object({
    ...evidence,
    schema: z.literal('nurbs-surface-iso-self-intersection/1'),
    status: z.enum(['present', 'iso-simple', 'unresolved']),
    axis,
    parameter,
    cells: index,
    isoAbsenceProven: z.boolean(),
    surfaceAbsenceProven: z.literal(false),
    isoCoverageComplete: z.boolean(),
    crossings: z.array(z.object({ ...crossing, method: z.literal('original-planar-krawczyk') })),
    unresolvedCurveParameters: z.array(pair),
  }),
}
