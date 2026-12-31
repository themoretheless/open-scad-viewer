import { callGeometryRust } from '../kernel'
import { sampleNurbsCurve } from '../../nurbsCurve'
import type { NurbsBrep } from './core'

/** What closing the gaps between unsewn faces did, without the model. */
export interface BrepGapReport {
  /** Pairs of free edges that were brought together by continuing both faces. */
  met: { edges: [string, string]; gapMm: number }[]
  skipped: { edges: [string, string]; gapMm: number; reason: string }[]
  sewnEdges: number
  /** Largest distance an old boundary was moved. */
  movedMm: number
  /** Free edges that are left. */
  freeEdges: number
  closed: boolean
  /** True when the closed shell became a body. */
  solid: boolean
  notSolid: string | null
}

/** Continuing a face may move its boundary farther than the gap when the faces meet at a flat angle. */
const MOVE_PER_GAP = 4

export function closeNurbsBrepGaps(model: NurbsBrep, maxGapMm: number): { model: NurbsBrep; report: BrepGapReport } {
  const result = callGeometryRust<
    Omit<BrepGapReport, 'freeEdges' | 'notSolid'> & {
      model: NurbsBrep
      freeEdges: number[]
      notSolid?: string | null
    }
  >('brep_close_gaps', {
    model,
    maxGapMm,
    maxMoveMm: maxGapMm * MOVE_PER_GAP,
    maxPairChecks: 1_000_000,
    maxCells: 1_000_000,
  })
  const { met, skipped, sewnEdges, movedMm, closed, solid } = result
  return {
    model: result.model,
    report: {
      met,
      skipped,
      sewnEdges,
      movedMm,
      closed,
      solid,
      freeEdges: result.freeEdges.length,
      notSolid: result.notSolid ?? null,
    },
  }
}

/** Points along the edges that belong to one face only, at most `limit` of them. */
export function freeEdgeLines(model: NurbsBrep, limit = 2_000): number[][][] {
  const { edges } = callGeometryRust<{ edges: { index: number }[] }>('brep_free_edges', {
    model,
    maxCells: 1_000_000,
  })
  return edges.slice(0, limit).map(({ index }) => {
    const { curve } = model.edges[index]!
    return sampleNurbsCurve(curve, curve.degree === 1 && curve.controlPoints.length === 2 ? 1 : 24)
  })
}
