import type { NurbsSurface } from '../../nurbsSurface'
import { callGeometryRust } from '../kernel'
import type { ExactAnalyticShellResult, NurbsBrep } from './core'

export type ShellDirection = 'inward' | 'outward'
export type MiterShellResult = Omit<ExactAnalyticShellResult, 'certificate'> & {
  certificate: { capability: 'miter-shell/1'; complete: true; notes: string[] }
}

/** Opening indices refer to the unmodified source B-rep, in its original face order. */
export function miterShell(
  model: NurbsBrep,
  openings: number[],
  thicknessMm: number,
  direction: ShellDirection,
  maxCells = 100000,
): MiterShellResult {
  return callGeometryRust('brep_miter_shell', { model, openings, thicknessMm, direction, maxCells })
}

export interface RuledVolumeReport {
  /** Sign of the Jacobian (u, v, source-to-cap). Null is inconclusive. */
  orientation: -1 | 1 | null
  cells: number
  unresolvedCell: [[number, number], [number, number]] | null
}

/** Prove global injectivity and rank for all rulings between continuous, clamped charts. */
export function inspectRuledVolume(surface: NurbsSurface, cap: NurbsSurface, maxCells = 100000): RuledVolumeReport {
  return callGeometryRust('nurbs_ruled_volume', { surface, cap, maxCells })
}

export interface ThickenSurfaceOptions {
  /** Withhold the model unless both the normal bound and the closed solid are proven. */
  requireSolid?: boolean
  /** A same-basis second cap. Omit to generate one. */
  cap?: NurbsSurface
  /** A null tolerance requests sampled construction. Authored caps require a positive tolerance. */
  normalToleranceMm?: number | null
  toleranceMm?: number
  maxCells?: number
  maxExactWork?: number
}
export interface ThickenedSurface {
  model: NurbsBrep | null
  stop:
    | 'ConstructedSampledThickness'
    | 'ConstructedCertifiedNormalDisplacement'
    | 'ConstructedCertifiedSolid'
    | 'VolumeEmbeddingUnresolved'
    | 'VolumeOrientationMismatch'
    | 'NormalOffsetUnresolved'
    | 'NormalOffsetExceedsTolerance'
    | 'RegularityUnresolved'
    | 'SourceDegenerate'
    | 'OffsetDegeneracy'
    | 'SampledToleranceNotMet'
    | 'AgreementUnresolved'
  maxSampledThicknessDeviationMm: number | null
  continuousThicknessErrorUpperMm: number | null
  roundingInclusiveThicknessCertified: boolean
  offsetFallbackReason: string | null
  solidGeometryCertified: boolean
  volumeEmbedding?: RuledVolumeReport | null
  regularityCells: number
  normalCells: number
  agreementCells: number
  agreementComplete: boolean
}

/** Signed displacement follows dS/du × dS/dv. The bound concerns corresponding
 * parameters on the two caps. Use requireSolid to include a proof on the full closed volume. */
export function thickenSurface(
  surface: NurbsSurface,
  thicknessMm: number,
  options: ThickenSurfaceOptions = {},
): ThickenedSurface {
  const {
    cap = null,
    normalToleranceMm = 1e-6,
    toleranceMm = 1e-6,
    maxCells = 100000,
    maxExactWork = 1000000,
  } = options
  return callGeometryRust('brep_thicken_surface', {
    ...(options.requireSolid === undefined ? {} : { requireSolid: options.requireSolid }),
    surface,
    thicknessMm,
    cap,
    normalToleranceMm,
    toleranceMm,
    maxCells,
    maxExactWork,
  })
}
