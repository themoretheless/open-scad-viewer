import { callGeometryRust } from '../kernel'
import type { NurbsBrep } from './core'

/** Where two faces of one body meet away from their common edges. */
export interface FaceMeeting {
  faces: [number, number]
  point: [number, number, number]
  how: 'through' | 'lying'
}
export interface BodyCheck {
  meetings: FaceMeeting[]
  checkedPairs: number
  /** Pairs that the work did not suffice for. */
  undecided: [number, number][]
  /** What the audit of a solid says against the body. */
  audit: string | null
}
/** Whether the faces of a body meet only at their common edges. */
export const checkBody = (model: NurbsBrep): BodyCheck => callGeometryRust('brep_check_faces', { model, work: 5_000 })
