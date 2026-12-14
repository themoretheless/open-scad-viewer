import type { NurbsSurface } from './nurbsSurface'
import { callGeometryRust } from './geometry/kernel'
import { isSurfaceAuditReport, type SurfaceSelfIntersectionReport } from './surfaceSelfIntersectionProtocol'
import { isSurfaceIsoAuditReport, type SurfaceIsoSelfIntersectionReport } from './surfaceIsoSelfIntersectionProtocol'

/** Axis is the varying direction. The fixed coordinate is normalized to the other active domain. */
export type SurfaceInspection =
  | { scope: 'surface'; maxSpans: number }
  | { scope: 'iso'; axis: 0 | 1; parameter: number; tolerance: number; maxSpans: number }
export type SurfaceEvidence = SurfaceSelfIntersectionReport | SurfaceIsoSelfIntersectionReport

export function validSurfaceEvidence(value: unknown, query: SurfaceInspection): value is SurfaceEvidence {
  if (query.scope === 'surface') return isSurfaceAuditReport(value) && value.maxSpans === query.maxSpans
  return (
    query.scope === 'iso' &&
    isSurfaceIsoAuditReport(value) &&
    value.maxSpans === query.maxSpans &&
    value.parameter === query.parameter &&
    value.axis === query.axis
  )
}

/** Original controls only. Never infer absence over the full patch from one fiber. */
export function inspectSurface(surface: NurbsSurface, query: SurfaceInspection): SurfaceEvidence {
  const { maxSpans } = query
  const result =
    query.scope === 'surface'
      ? callGeometryRust('nurbs_surface_self_intersection_audit', { surface, maxSpans })
      : callGeometryRust('nurbs_surface_iso_self_intersection_audit', {
          surface,
          maxSpans,
          axis: query.axis,
          parameter: query.parameter,
          tolerance: query.tolerance,
        })
  if (!validSurfaceEvidence(result, query)) throw Error('Inconsistent NURBS surface inspection report')
  return result
}
