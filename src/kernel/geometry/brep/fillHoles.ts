import { callGeometryRust } from '../kernel'
import type { NurbsBrep } from './core'
import type { FilledHole, FillJoin } from './directEdit'

/** What closing the holes of an open shell did, without the model. */
export interface BrepFillReport {
  filled: FilledHole[]
  skipped: { edges: string[]; reason: string }[]
  /** Tolerance of the model, larger than before when a face needed it. */
  toleranceMm: number
  freeEdges: number
  closed: boolean
  /** True when the closed shell became a body. */
  solid: boolean
  notSolid: string | null
}

/** Give every hole of the shells one face with any number of sides. */
export function fillNurbsBrepHoles(model: NurbsBrep, join: FillJoin): { model: NurbsBrep; report: BrepFillReport } {
  const { validation: _validation, ...result } = callGeometryRust<
    Omit<BrepFillReport, 'freeEdges' | 'notSolid'> & {
      model: NurbsBrep
      validation: unknown
      freeEdges: number[]
      notSolid?: string | null
    }
  >('brep_fill_holes', { model, join, maxCells: 1_000_000 })
  const { model: filled, ...report } = result
  return { model: filled, report: { ...report, freeEdges: result.freeEdges.length, notSolid: result.notSolid ?? null } }
}
