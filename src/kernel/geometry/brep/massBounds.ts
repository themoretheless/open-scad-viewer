import { callGeometryRust } from '../kernel'
import type { CertifiedInterval, NurbsBrep } from './core'

type Row = [CertifiedInterval, CertifiedInterval, CertifiedInterval]
/** Outward-rounded enclosures of the integrals over the stored boundary of a closed body. */
export interface BrepMassBounds {
  surfaceAreaMm2: CertifiedInterval
  signedVolumeMm3: CertifiedInterval
  centroid: Row
  inertiaMm5: [Row, Row, Row]
  scaleMm: number
  /** False when the cell budget ran out first: the enclosures hold but are wider than asked. */
  withinTolerance: boolean
  cells: number
  strips: number
  exactWork: number
  /** Face corners closed by a straight UV segment within the model tolerance, and the widest one. */
  joints: number
  widestJointMm: number
  audit: {
    ok: boolean
    bodyCount: number
    shellCount: number
    selfIntersectionComplete: boolean
    selfIntersectionPairsChecked: number
    selfIntersectionPairsCandidate: number
  }
}

export const boundNurbsBrepMass = (model: NurbsBrep, relativeWidth = 1e-6, maxCells = 200_000): BrepMassBounds =>
  callGeometryRust('brep_mass_bounds', { model, relativeWidth, maxCells })
