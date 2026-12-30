import { callGeometryRust } from '../kernel'
import type { RustChangeSet } from '../../../core/topologyLineage'
import type { NurbsBrep } from './core'
import type { NurbsSurface } from '../../nurbsSurface'

export const chamferNurbsBrep = (model: NurbsBrep, edge: number, size: number): NurbsBrep =>
  callGeometryRust('brep_nurbs_chamfer', { model, edge, size })
export const chamferNurbsBrepEdges = (model: NurbsBrep, edges: number[], size: number): NurbsBrep =>
  callGeometryRust('brep_nurbs_chamfer_edges', { model, edges, size })
export const filletNurbsBrep = (model: NurbsBrep, edge: number, radius: number, segments = 12): NurbsBrep =>
  callGeometryRust('brep_nurbs_fillet', { model, edge, radius, segments })
export const filletNurbsBrepEdges = (model: NurbsBrep, edges: number[], radius: number, segments = 12): NurbsBrep =>
  callGeometryRust('brep_nurbs_fillet_edges', { model, edges, radius, segments })
export interface AuditedBrepFeature {
  model: NurbsBrep
  certificate: {
    capability:
      | 'analytic-multi-edge-fillet/1'
      | 'exact-parallel-frame-sweep/1'
      | 'exact-convex-straight-edge-chamfer/1'
      | 'exact-convex-prism-edge-fillet/1'
      | 'exact-simple-prism-convex-edge-fillet/1'
      | 'exact-annular-circular-edge-fillet/1'
      | 'exact-layered-prism-edge-fillet/1'
      | 'general-edge-finish/1'
      | 'analytic-solid-loft/2'
      | 'exact-parallel-frame-sweep/2'
      | 'exact-variable-radius-fillet/1'
      | 'exact-valence3-corner-blend/1'
    complete: true
    notes: string[]
  }
  context: { version: number; canonical: string }
  evidenceClaimCount: number
  audit: {
    ok: true
    bodyCount: number
    shellCount: number
    selfIntersectionPairsCandidate: number
    selfIntersectionComplete: boolean
    selfIntersectionPairsChecked: number
  }
  changeSet: RustChangeSet
  namingComplete: true
}
/** Experimental geometry result; it must not enter the audited commit path. */
export interface PartialAnnularPreview {
  model: NurbsBrep
  changeSet: RustChangeSet
  qualification: {
    status: 'preview-only'
    commitAllowed: false
    boundaryIntersectionProof: 'unqualified'
    transitionContinuityProof: 'unqualified'
  }
}
export const partialAnnularPreview = (model: NurbsBrep, edge: number, radius: number): PartialAnnularPreview =>
  callGeometryRust('brep_nurbs_partial_annular_preview', { model, edge, radius })
export const auditedMultiEdgeFillet = (model: NurbsBrep, edges: number[], radius: number): AuditedBrepFeature =>
  callGeometryRust('brep_nurbs_audited_multi_edge_fillet', { model, edges, radius })
/** Exact equal-distance chamfer on a connected open/closed convex edge selection. */
export const exactConvexChamfer = (model: NurbsBrep, edges: number[], distance: number): AuditedBrepFeature =>
  callGeometryRust('brep_nurbs_exact_convex_chamfer', { model, edges, distance })
/** Rounds or bevels edges of any body, with every edge that goes on smoothly. */
export const generalEdgeFinish = (
  model: NurbsBrep,
  edges: number[],
  size: number,
  kind: 'fillet' | 'chamfer',
): AuditedBrepFeature => callGeometryRust('brep_nurbs_general_edge_finish', { model, edges, size, kind })
/** Rounds a straight edge or an arc of any body; the radius changes from its first vertex to its second. */
export const taperedEdgeRound = (
  model: NurbsBrep,
  edge: number,
  [size, endSize]: [number, number],
): AuditedBrepFeature =>
  callGeometryRust('brep_nurbs_general_edge_finish', { model, edges: [edge], size, endSize, kind: 'fillet' })
/**
 * Faces that take over the curvature of both neighbours. They touch these where rounds of the same radii would.
 * Two different sizes take one edge, from its first vertex to its second.
 */
export const smoothEdgeFinish = (
  model: NurbsBrep,
  edges: number[],
  [size, endSize]: [number, number],
): AuditedBrepFeature =>
  callGeometryRust('brep_nurbs_general_edge_finish', { model, edges, size, endSize, kind: 'smooth' })
/** Exact cylindrical rounds on selected longitudinal edges of a rigidly placed convex prism. */
export const exactConvexPrismFillet = (model: NurbsBrep, edges: number[], radius: number): AuditedBrepFeature =>
  callGeometryRust('brep_nurbs_exact_convex_prism_fillet', { model, edges, radius })
export interface AxialG2BodyInputs {
  supports: [NurbsSurface, NurbsSurface]
  walls: [NurbsSurface, NurbsSurface]
  along: [number, number]
  at: [number, number]
  gains: [number, number]
  projection: [[number, number, number], [number, number, number]]
  toleranceMm: number
}
export const axialG2Body = (inputs: AxialG2BodyInputs): NurbsBrep =>
  callGeometryRust('brep_nurbs_axial_g2_body', { ...inputs })

export const roundedRimG2Body = (model: NurbsBrep, edge: number): NurbsBrep =>
  callGeometryRust('brep_rounded_rim_g2_body', { model, edge })

export const roundedRimG2Candidate = (model: NurbsBrep, edge: number): NurbsBrep =>
  callGeometryRust('brep_rounded_rim_g2_candidate', { model, edge })

export const openRimG2Body = (model: NurbsBrep, edge: number, setbacks: [number, number]): NurbsBrep =>
  callGeometryRust('brep_nurbs_open_rim_g2_body', { model, edge, setbacks })

export const openRimG2Strip = (model: NurbsBrep, edge: number, setback: number): NurbsSurface =>
  callGeometryRust('brep_nurbs_open_rim_g2_strip', { model, edge, setback })

export const exactSimplePrismFillet = (model: NurbsBrep, edges: number[], radius: number): AuditedBrepFeature =>
  callGeometryRust('brep_nurbs_exact_simple_prism_fillet', { model, edges, radius })
/** Exact linear radius law on one vertical cuboid edge; constant-radius pairs refuse. */
export const exactVariableRadiusFillet = (
  model: NurbsBrep,
  edges: number[],
  radii: [number, number][],
): AuditedBrepFeature => callGeometryRust('brep_nurbs_exact_variable_radius_fillet', { model, edges, radii })
/** Exact equal-radius sphere+cylinder valence-3 blend at any corner of a rigidly placed cuboid. */
export const exactValence3CornerBlend = (model: NurbsBrep, edges: number[], radius: number): AuditedBrepFeature =>
  callGeometryRust('brep_nurbs_exact_valence3_corner_blend', { model, edges, radius })
export const auditedParallelFrameSweep = (
  profile: [number, number][],
  path: [number, number, number][],
  frameLaw: 'fixed' | 'rotation-minimizing' | 'rmf' = 'rmf',
): AuditedBrepFeature => callGeometryRust('brep_nurbs_audited_parallel_frame_sweep', { profile, path, frameLaw })
/** Exact indexed 3..16-section rational ruled/Bezier solid loft successor. */
export const auditedMultiSectionLoft = (sections: [number, number, number][][]): AuditedBrepFeature =>
  callGeometryRust('brep_nurbs_audited_multi_section_loft_v2', { sections })
/** Exact open bent degree-1 Bezier path with bounded discrete RMF, twist, and positive scale laws. */
export const auditedBentRmfSweep = (
  profile: [number, number][],
  path: [number, number, number][],
  twistRadians: number[],
  scales: number[],
): AuditedBrepFeature =>
  callGeometryRust('brep_nurbs_audited_bent_rmf_sweep_v2', { profile, path, twistRadians, scales })
