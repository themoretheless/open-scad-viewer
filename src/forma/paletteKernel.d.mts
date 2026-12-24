export interface WorkbenchInput {
  width: number
  height: number
  dockOpen: boolean
  sketchPane: boolean
  split: number
  commandActive: boolean
}

export interface WorkbenchDimensions {
  dockWidth: number
  dockRail: number
  commandWidth: number
  splitter: number
  viewportMin: number
  sketchMin: number
  stackedMinHeight: number
  compactMaxWidth: number
}

export interface WorkbenchLayout {
  dock: number
  sketch: number
  viewport: number
  command: number
  split: number
  stacked: boolean
  fits: boolean
}

export function scoreField(value: string, query: string): number
export function workbenchLayout(input: WorkbenchInput, dimensions: WorkbenchDimensions): WorkbenchLayout
export function extrusionDistance(
  plane: { origin: ArrayLike<number>; u: ArrayLike<number>; v: ArrayLike<number> },
  offset: number,
  geometry: ArrayLike<number>,
  kind: 0 | 1 | 2,
): { error: number; height: number }

export function sketchOutline(
  shape: 'rectangle' | 'circle' | 'arc',
  a: [number, number],
  b: [number, number],
): [number, number][]
export function sampleSketchCurve(curve: {
  kind: 'circle' | 'arc'
  center: [number, number]
  radius: number
  start: number
  sweep: number
}): [number, number][]
export function orbitProjector(yaw: number, pitch: number): (point: number[]) => [number, number, number]
export function orbitFaceShade(light: [number, number, number]): number
export function orbitDrag(yaw: number, pitch: number, dx: number, dy: number): { yaw: number; pitch: number }
export function splitAt(position: number, width: number): number
export function splitStep(current: number, direction: -1 | 0 | 1): number

export function sampleSlot(a: [number, number], b: [number, number], width: number): [number, number][]
export function nearestSketchEdge(
  points: readonly [number, number][],
  closed: boolean,
  p: [number, number],
): [number, number, number] | null

type SlotDefinition = { a: [number, number]; b: [number, number]; width: number }
export function slotDimensions(slot: SlotDefinition): { length: number; width: number; centerDistance: number } | null
export function resizeSlot(slot: SlotDefinition, change: { length?: number; width?: number }): SlotDefinition | null

export function revolveSide(points: readonly (readonly number[])[], axis: 'x' | 'y', offset: number): number
export function radialProfile(
  points: readonly (readonly number[])[],
  axis: 'x' | 'y',
  offset: number,
): [number, number][]

export function historyTransition<T>(
  entries: T[],
  cursor: number,
  operation: 'commit' | 'undo' | 'redo' | 'trim',
  previous: T,
  retained?: number,
): { cursor: number; entries: T[] } | null

export function validateNewGroup(name: string, exists: boolean): void
export function moveSceneGroup(
  objects: { id: string; group?: string }[],
  selectedIds: readonly string[],
  target: string,
): void

export function validGroupHierarchy(parents: readonly number[]): boolean
export function changeGroupParent(parents: readonly number[], group: number, parent: number): boolean
export function groupTree(parents: readonly number[], root?: number): [number, number][]

export function materialChannelsValid(metallic: unknown, roughness: unknown, opacity: unknown): boolean
export function shadedMaterialColor(color: string, shade: number): string

export function editSurfaceDirections(
  ids: string[],
  directions: boolean[],
  toggle: number | null,
): { ids: string[]; directions: boolean[] }

type StationPoint = [number, number, number]
export function sweepTwistStep(turn: number, length: number, radius: number, tolerance: number): number
export function sweepStationFrames(
  points: readonly StationPoint[],
  initial: StationPoint,
  closed: boolean,
  start?: StationPoint,
  end?: StationPoint,
  closeSeam?: boolean,
  turn?: number,
): Array<{ origin: StationPoint; t: StationPoint; r: StationPoint; s: StationPoint }>

export function floorGridSpacing(size: number, step: number): { fine: number; opacity: number }

export function solidDockTransition(
  open: boolean,
  tab: 'scene' | 'props',
  action: string,
  choice: unknown,
): { open: boolean; tab: 'scene' | 'props' }

export function fitProjectedPoints<T>(
  points: readonly T[],
  project: (p: T) => readonly number[],
): { center: [number, number]; size: number }

export function nearestMeshTriangle(
  point: [number, number],
  camera: { yaw: number; pitch: number },
  mesh: { positions: ArrayLike<number>; indices: ArrayLike<number> },
): { triangle: number; distance: number } | null

export function splitPlaneCorners(
  axis: 'x' | 'y' | 'z',
  distance: number,
  positions: ArrayLike<number>,
): [number, number, number][]

export function updateEdgeSelection(ids: number[], index: number, append?: boolean, toggle?: boolean): number[]
export function choiceIndex(current: number, first: number, last: number, key: number): number
export function pickSubtractOperand(
  a: string[],
  b: string[],
  active: 'a' | 'b',
  id: string,
  extend: boolean,
): { a: string[]; b: string[] }
