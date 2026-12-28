import type { PolygonMesh } from './geometry/polygon'
import { callGeometryRust } from './geometry/kernel'
import type { StrengthMaterial } from './solidStrength'

type Vec3 = [number, number, number]
/** A body with the faces that hold it and carry its loads. */
export interface LoadedPart {
  mesh: PolygonMesh
  /** Triangle indexes of the faces that do not move. */
  fixed: number[]
  /** Triangle indexes of the loaded faces for every load. */
  loaded: number[][]
}
export interface SolidLightenRequest extends LoadedPart {
  forcesN: Vec3[]
  buildDir: Vec3
  /** Bricks in the volume of the body; members thinner than about three of them do not appear. */
  cells: number
  material: StrengthMaterial
  /** Share of the volume to keep, from 0.05 to 0.95. */
  share: number
}
export interface SolidLightenResult extends LoadedPart {
  bodyVolumeMm3: number
  volumeMm3: number
}

/**
 * The same part without the material that carries little under these loads. The
 * fixed and loaded faces stay whole. This is a shape, not a proof of strength:
 * analyse it with `solveSolidStrength`.
 */
export function lightenSolid(request: SolidLightenRequest): SolidLightenResult {
  const { mesh, fixed, loaded, forcesN, buildDir, cells, material, share } = request
  if (loaded.length !== forcesN.length) throw Error('Every load needs its faces.')
  const marks = new Array<number>(mesh.indices.length / 3).fill(0)
  for (const triangle of fixed) marks[triangle] = 1
  loaded.forEach((triangles, i) => {
    for (const triangle of triangles) {
      if (marks[triangle]! & 1) throw Error('A fixed face cannot carry the load.')
      marks[triangle]! |= 2 << i
    }
  })
  const { positions, indices, ...rest } = callGeometryRust<
    Omit<SolidLightenResult, 'mesh'> & { positions: number[]; indices: number[] }
  >('solid_lighten', {
    positions: Array.from(mesh.positions),
    indices: Array.from(mesh.indices),
    marks,
    forcesN,
    buildDir,
    cells,
    material,
    share,
  })
  return { mesh: { positions: new Float64Array(positions), indices: new Uint32Array(indices) }, ...rest }
}

export function isSolidLightenResult(value: unknown, loads: number): value is SolidLightenResult {
  const v = value as SolidLightenResult | null
  if (!v?.mesh || !(v.volumeMm3 > 0) || !(v.bodyVolumeMm3 >= v.volumeMm3)) return false
  const { positions, indices } = v.mesh
  const below = (list: unknown, count: number) =>
    Array.isArray(list) && list.every(i => Number.isInteger(i) && i >= 0 && i < count)
  const triangles = indices.length / 3
  return (
    positions.length % 3 === 0 &&
    Array.from(positions).every(Number.isFinite) &&
    Number.isInteger(triangles) &&
    below(Array.from(indices), positions.length / 3) &&
    below(v.fixed, triangles) &&
    Array.isArray(v.loaded) &&
    v.loaded.length === loads &&
    v.loaded.every(list => below(list, triangles))
  )
}
