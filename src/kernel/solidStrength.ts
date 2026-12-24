import type { PolygonMesh } from './geometry/polygon'
import { callGeometryRust } from './geometry/kernel'

type Vec3 = [number, number, number]
export interface StrengthMaterial {
  youngMpa: number
  layerYoungMpa: number
  poisson: number
  tensionMpa: number
  compressionMpa: number
  layerTensionMpa: number
  layerShearMpa: number
}
/** Solid walls of this thickness, the top and bottom included, around a cellular inside. */
export interface StrengthInfill {
  wallMm: number
  /** Share of plastic inside, from 0.05 to 0.5. */
  density: number
}
export interface SolidStrengthRequest {
  mesh: PolygonMesh
  /** Triangle indexes of the faces that do not move. */
  fixed: number[]
  /** Triangle indexes of the faces that share the force by area. */
  loaded: number[]
  forceN: Vec3
  /** Direction in which the layers stack up. */
  buildDir: Vec3
  /** Mesh cells in the volume of the body. */
  cells: number
  material: StrengthMaterial
  /** Leave out for a part that is solid throughout. */
  infill?: StrengthInfill | undefined
}
export type StrengthMode = 'tension' | 'compression' | 'layer-tension' | 'layer-shear'
export interface StrengthLevel {
  cellMm: number
  elements: number
  nodes: number
  maxDisplacementMm: number
  /** Largest share of a material limit; the body fails at 1. */
  maxUse: number
  maxVonMisesMpa: number
  mode: StrengthMode
  criticalMm: Vec3
  /** The weakest place lies in the infill, below the surface. */
  criticalInside: boolean
  meshVolumeMm3: number
  /** Volume of the plastic in the part. */
  plasticVolumeMm3: number
  balanceError: number
}
export interface SolidStrengthResult {
  /** Coarse, then fine. */
  levels: [StrengthLevel, StrengthLevel]
  bodyVolumeMm3: number
  displacementChange: number
  useChange: number
  /** The two levels agree within 10%. */
  settled: boolean
  /** The mesh keeps the volume of the body within 5%. */
  bodyResolved: boolean
  /**
   * The body folds when the force grows `factor` times; `null` when the material
   * fails long before. Without `settled` it may fold earlier.
   */
  buckling: { factor: number | null; settled: boolean }
  field: { positions: number[]; indices: number[]; displacements: number[]; use: number[] }
}

const FIXED = 1,
  LOADED = 2

/** Displacements, use of the material and stability of a finished printed body under one static force. */
export function solveSolidStrength(request: SolidStrengthRequest): SolidStrengthResult {
  const { mesh, fixed, loaded, forceN, buildDir, cells, material, infill } = request
  const groups = new Array<number>(mesh.indices.length / 3).fill(0)
  for (const triangle of fixed) groups[triangle] = FIXED
  for (const triangle of loaded) {
    if (groups[triangle] === FIXED) throw Error('A fixed face cannot carry the load.')
    groups[triangle] = LOADED
  }
  return callGeometryRust<SolidStrengthResult>('solid_strength', {
    positions: Array.from(mesh.positions),
    indices: Array.from(mesh.indices),
    groups,
    fixedGroups: [FIXED],
    loads: [{ group: LOADED, forceN }],
    buildDir,
    cells,
    material,
    infill: infill ?? null,
  })
}

const MODES: readonly string[] = ['tension', 'compression', 'layer-tension', 'layer-shear']
const finite = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value)
const numbers = (value: unknown): value is number[] => Array.isArray(value) && value.every(finite)

function isLevel(value: unknown): value is StrengthLevel {
  const level = value as StrengthLevel | null
  return (
    !!level &&
    [
      level.cellMm,
      level.elements,
      level.nodes,
      level.maxDisplacementMm,
      level.maxUse,
      level.maxVonMisesMpa,
      level.meshVolumeMm3,
      level.plasticVolumeMm3,
      level.balanceError,
    ].every(x => finite(x) && x >= 0) &&
    MODES.includes(level.mode) &&
    typeof level.criticalInside === 'boolean' &&
    numbers(level.criticalMm) &&
    level.criticalMm.length === 3
  )
}

export function isSolidStrengthResult(value: unknown): value is SolidStrengthResult {
  const v = value as SolidStrengthResult | null
  if (!v || !Array.isArray(v.levels) || v.levels.length !== 2 || !v.levels.every(isLevel)) return false
  if (![v.bodyVolumeMm3, v.displacementChange, v.useChange].every(finite)) return false
  if (typeof v.settled !== 'boolean' || typeof v.bodyResolved !== 'boolean') return false
  const b = v.buckling
  if (!b || typeof b.settled !== 'boolean' || !(b.factor === null || (finite(b.factor) && b.factor > 0))) return false
  const f = v.field
  if (!f || ![f.positions, f.indices, f.displacements, f.use].every(numbers)) return false
  const vertices = f.use.length
  return (
    f.positions.length === 3 * vertices &&
    f.displacements.length === 3 * vertices &&
    f.indices.length % 3 === 0 &&
    f.indices.every(i => Number.isInteger(i) && i >= 0 && i < vertices)
  )
}
