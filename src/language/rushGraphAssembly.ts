export type Frame = { origin: [number, number, number]; rotation: [number, number, number] }
export type AssemblyComponent = {
  id: string
  input: string
  anchors: Array<Frame & { id: string }>
  placement?: Frame
  mate?: {
    component: string
    anchor: string
    own_anchor: string
    gap: number
    rotation: [number, number, number]
    joint?: { kind: 'revolute' | 'slider'; position: number; min: number; max: number; free?: boolean }
  }
}
export type Matrix = number[]
export type PlacedAssemblyComponent = {
  id: string
  input: string
  joint: NonNullable<NonNullable<AssemblyComponent['mate']>['joint']> | null
  matrix: Matrix
  anchors: Array<{ id: string; matrix: Matrix }>
}
export type MechanismReport = {
  path: string
  status: 'solved' | 'movable'
  remaining_freedom: number
  steps: number
  joints: Array<{ component: string; kind: 'revolute' | 'slider'; position: number; at_limit: boolean }>
  /** How fast the free joints follow each other joint of the closed chains, in units of their positions. */
  drives: Array<{
    component: string
    kind: 'revolute' | 'slider'
    status: 'moves' | 'locked' | 'undecided'
    rates: Array<{ component: string; rate: number }>
  }>
  closures: Array<{ id: string; kind: 'point' | 'hinge' | 'slide'; gap_mm: number; gap_degrees: number }>
}
