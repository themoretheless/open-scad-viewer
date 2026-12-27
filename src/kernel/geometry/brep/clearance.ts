import { callGeometryRust } from '../kernel'
import type { NurbsBrep } from './core'
import type { NurbsCurve } from '../../nurbsCurve'

export interface SolidClearance {
  status: 'clear' | 'vertexBelowMinimum' | 'inconclusive' | 'workLimit'
  method: 'controlBox' | 'projection' | 'ringEnvelope' | 'radialEnvelope' | 'none'
  minimumMm: number
  lowerMm: number
  vertexPair: [number, number] | null
  vertexUpperMm: number | null
  workUsed: number
  ringCells: number
  radialCells: number
  inputSelfIntersectionComplete: [boolean, boolean]
}

export function checkSolidClearance(
  first: NurbsBrep,
  second: NurbsBrep,
  minimumMm: number,
  maxWork = 100000,
): SolidClearance {
  return callGeometryRust('brep_check_clearance', { first, second, minimumMm, maxWork })
}

export interface SolidAssemblyReport {
  status: SolidClearance['status']
  minimumMm: number
  lowerMm: number | null
  workUsed: number
  pairCount: number
  blockingPair: [number, number] | null
  pairs: (SolidClearance & { parts: [number, number] })[]
  remaps: { from: string; to: string }[][]
  inputSelfIntersectionComplete: boolean[]
}
export interface SolidAssembly {
  model: NurbsBrep | null
  report: SolidAssemblyReport
}

export function assembleSolids(parts: readonly NurbsBrep[], minimumMm: number, maxWork = 100000): SolidAssembly {
  return callGeometryRust('brep_assemble_solids', { parts, minimumMm, maxWork })
}

export interface SolidMotionReport {
  status: SolidClearance['status']
  minimumMm: number
  lowerMm: number | null
  domain: [number, number]
  certifiedUntil: number | null
  translationMm: [number, number, number]
  placementErrorMm: number
  intervals: (SolidClearance & { span: number; parameter: [number, number]; vertexParameter: number | null })[]
  cells: number
  workUsed: number
  inputSelfIntersectionComplete: [boolean, boolean]
}

export function moveWithClearance(
  moving: NurbsBrep,
  fixed: NurbsBrep,
  trajectory: NurbsCurve | readonly (readonly [number, number, number])[],
  minimumMm: number,
  maxWork = 100000,
): { model: NurbsBrep | null; report: SolidMotionReport } {
  return callGeometryRust('brep_move_with_clearance', { moving, fixed, trajectory, minimumMm, maxWork })
}

export interface SolidTurnReport extends Omit<
  SolidMotionReport,
  'domain' | 'certifiedUntil' | 'translationMm' | 'intervals'
> {
  certifiedUntilDeg: number | null
  /** Each interval is checked at its middle for the gap plus `reachMm`, the way to its ends. */
  intervals: (SolidClearance & { degrees: [number, number]; reachMm: number })[]
}

export function turnWithClearance(
  moving: NurbsBrep,
  fixed: NurbsBrep,
  turn: {
    originMm: readonly [number, number, number]
    axis: readonly [number, number, number]
    angleDeg: number
    /** Shift by the end of the way; it grows in proportion to the angle. */
    shiftMm?: readonly [number, number, number]
    minimumMm: number
    maxWork?: number
  },
): { model: NurbsBrep | null; report: SolidTurnReport } {
  return callGeometryRust('brep_turn_with_clearance', { moving, fixed, maxWork: 100000, shiftMm: [0, 0, 0], ...turn })
}
