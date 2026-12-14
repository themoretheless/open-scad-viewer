import { callGeometryRust } from '../kernel'
import type { BrepGearSpec, NurbsBrep } from './core'

export type BoreEnd =
  | { kind: 'sharp' }
  | { kind: 'round'; radiusMm: number }
  | { kind: 'counterbore'; radiusMm: number; depthMm: number }
  | { kind: 'chamfer'; widthMm: number; depthMm: number }

export interface AnnularChannel {
  radiiMm: [number, number]
  zMm: [number, number]
}

export interface BorePlan {
  boreRadiusMm: number
  /** Optional preliminary Boolean difference against the through cylinder. */
  cutHeightMm?: number
  /** First the mouth on the zero plane, then the upper end. */
  ends: [BoreEnd, BoreEnd]
  channel?: AnnularChannel
}

export interface FinishedBoreReport {
  sourceFaces: number
  cutFaces: number
  resultFaces: number
  resultShells: number
  capFaces: [number, number]
  wallFaces: number[]
  heightMm: number
  exteriorRadiusLowerMm: number
  boreRadiusUpperMm: number
  radialClearanceLowerMm: number
  endCutMm3: [number, number]
  channelVolumeMm3: number
}

export interface BoreTube {
  kind: 'tube'
  origin: [number, number, number]
  axis: [number, number, number]
  innerRadius: number
  outerRadius: number
  height: number
}
export type BoreOperand = NurbsBrep | ({ kind: 'gear' } & BrepGearSpec) | BoreTube
export type BoreResult = { report: FinishedBoreReport; metadataLoss: string[] }
export type BoreStepOptions = { units: 'mm' | 'cm' | 'm' | 'in'; sharePoints: boolean }

/** Edit the wall and end profiles of a through bore along the positive Z axis. */
export function finishBore(model: BoreOperand, plan: BorePlan): BoreResult & { model: NurbsBrep; step: null }
export function finishBore(
  model: BoreOperand,
  plan: BorePlan,
  step: BoreStepOptions,
): BoreResult & { model: null; step: string }
export function finishBore(
  model: BoreOperand,
  plan: BorePlan,
  step?: BoreStepOptions,
): BoreResult & { model: NurbsBrep | null; step: string | null } {
  return callGeometryRust('brep_finish_bore', { model, ...plan, ...(step ? { step } : {}) })
}

/** Divide the certified radial clearance for two independently sampled
 * boundaries. Keep a separate target for small end blends. */
export function boreDisplayTolerance(plan: BorePlan, report: FinishedBoreReport) {
  let target = Math.min(0.02, report.radialClearanceLowerMm / 6)
  for (const end of plan.ends) if (end.kind === 'round') target = Math.min(target, end.radiusMm / 10)
  return target
}
