import { callGeometryRust } from '../kernel'
import type { RustChangeSet } from '../../../core/topologyLineage'
import type { NurbsBrep } from './core'

export type BrepBooleanOperation = 'union' | 'difference' | 'intersection' | 'xor'
export interface CertifiedCurvedGraphBoolean {
  model: NurbsBrep
  certificate: {
    capability: 'nurbs-boolean-bezier-le3/3'
    status: 'Complete'
    operation: 'intersection' | 'difference'
    axis: 'U' | 'V'
    fixedParameter: number
    lineage: { sourceFace: string; retainedFace: string; deletedRegion: string; generatedIntersectionEdge: string }
    tensorCells: number
    exactCorrespondence: true
    sew: { matched: number; complete: true; displacementBudgetOk: true }
    audit: {
      ok: true
      bodyCount: 1
      shellCount: 1
      selfIntersectionPairsCandidate: number
      selfIntersectionComplete: boolean
      selfIntersectionPairsChecked: number
      notes: string[]
    }
    changeSet: RustChangeSet
    namingComplete: true
    noFallback: true
    separationProof: true
  }
}
export const createCanonicalBezierGraphSolid = (degreeU: 2 | 3, degreeV: 2 | 3): NurbsBrep =>
  callGeometryRust('brep_nurbs_canonical_graph_solid_v3', { degreeU, degreeV })
export const certifiedCurvedGraphBoolean = (
  a: NurbsBrep,
  b: NurbsBrep,
  operation: 'intersection' | 'difference',
): CertifiedCurvedGraphBoolean => callGeometryRust('brep_nurbs_boolean_bezier_le3_v3', { a, b, operation })
export interface CertifiedSuccessorGraphBoolean extends Omit<CertifiedCurvedGraphBoolean, 'certificate'> {
  certificate: Omit<CertifiedCurvedGraphBoolean['certificate'], 'capability'> & {
    capability: 'nurbs-boolean-bezier-le3/4' | 'nurbs-boolean-bezier-le3/5'
    homogeneousRootProof: boolean
    denominatorLowerBound: number
    weightConditionNumber: number
    resourceBound: number
  }
}
export interface CertifiedContainedGraphBoolean {
  model: NurbsBrep
  certificate: {
    capability: 'nurbs-boolean-bezier-le3/4'
    status: 'Complete'
    operation: 'union' | 'intersection' | 'difference'
    relation: 'graph-strictly-contains-affine-cutter'
    strictUvMargin: number
    floorClearance: number
    roofClearance: number
    cavityProof: boolean
    separationProof: true
    audit: { ok: true; bodyCount: number; shellCount: number; notes: string[] }
    changeSet: RustChangeSet
    namingComplete: true
    noFallback: true
  }
}
export const createCanonicalRationalGraphSolid = (degreeU: 2 | 3, degreeV: 2 | 3): NurbsBrep =>
  callGeometryRust('brep_nurbs_canonical_rational_graph_solid_v5', { degreeU, degreeV })
export const certifiedUnequalSpanGraphBoolean = (
  a: NurbsBrep,
  b: NurbsBrep,
  operation: 'intersection' | 'difference',
): CertifiedSuccessorGraphBoolean => callGeometryRust('brep_nurbs_boolean_bezier_le3_v4_unequal', { a, b, operation })
export const certifiedContainedGraphBoolean = (
  graph: NurbsBrep,
  cutter: NurbsBrep,
  operation: 'union' | 'intersection' | 'difference',
): CertifiedContainedGraphBoolean =>
  callGeometryRust('brep_nurbs_boolean_bezier_le3_v4_containment', { graph, cutter, operation })
export const certifiedRationalGraphBoolean = (
  a: NurbsBrep,
  b: NurbsBrep,
  operation: 'intersection' | 'difference',
): CertifiedSuccessorGraphBoolean => callGeometryRust('brep_nurbs_boolean_bezier_le3_v5_rational', { a, b, operation })
export interface GeneralNurbsBooleanResult {
  model: NurbsBrep
  certificate: {
    capability: 'nurbs-boolean/1'
    authority: 'author-general-nurbs-boolean'
    status: 'Complete'
    operation: 'union' | 'intersection' | 'difference'
    operandOrder: 'source-tool' | 'tool-source'
    exactRegionMembership: true
    partitionCells: number
    cavityCount: number
    branchGraph: {
      components: number
      fragments: number
      candidateSpanPairs: number
      sourceSpanCount: [number, number]
      denominatorLowerBound: number
      complete: true
    }
    uv: { tensorCells: number; branches: number; materialCells: number; holeCells: number; complete: true }
    exactCurvePcurveCount: number
    ssReportsComplete: true
    ssFacePairs: number
    sew: { matched: number; complete: true; displacementBudgetOk: true }
    audit: {
      ok: true
      bodyCount: number
      shellCount: number
      selfIntersectionPairsCandidate: number
      selfIntersectionComplete: boolean
      selfIntersectionPairsChecked: number
      notes: string[]
    }
    changeSet: RustChangeSet
    naming: { split: number; retained: number; deleted: number; generated: number; operationStable: true }
    resultComponents: number
    resultFaces: number
    noFallback: true
  }
}
export const createCanonicalMultispanGraphSolid = (spansU: 1 | 2, spansV: 1 | 2): NurbsBrep =>
  callGeometryRust('brep_nurbs_canonical_multispan_graph_solid', { spansU, spansV })
/** Strict certificate-bearing product operation; never crosses to mesh/Manifold. */
export const generalNurbsBoolean = (
  a: NurbsBrep,
  b: NurbsBrep,
  operation: 'union' | 'intersection' | 'difference',
): GeneralNurbsBooleanResult => callGeometryRust('brep_nurbs_boolean_general', { a, b, operation })
/** Model-only compatibility projection delegates to the strict product operation. */
export const generalNurbsBooleanModel = (
  a: NurbsBrep,
  b: NurbsBrep,
  operation: 'union' | 'intersection' | 'difference',
): NurbsBrep => generalNurbsBoolean(a, b, operation).model
export const booleanNurbsBrep = (a: NurbsBrep, b: NurbsBrep, operation: BrepBooleanOperation): NurbsBrep =>
  callGeometryRust('brep_nurbs_boolean', { a, b, operation })
