import type { MeshData } from '../core/mesh'
import { callGeometryRust } from './geometry/kernel'
import { flattenGroupGeometry } from './meshFlatten'

export type SectionSource = Pick<MeshData, 'vertices' | 'indices' | 'transform'>

export interface SceneSectionBody {
  /** Outlines in the plane, millimetres: the two axes that follow the normal in the order x, y, z. */
  outlines: { points: [number, number][]; hole: boolean }[]
  areaMm2: number
  perimeterMm: number
}
export interface SceneSection {
  /** One entry per body; null when the body is not a closed solid. */
  bodies: (SceneSectionBody | null)[]
}

interface PlaneSection {
  contours: { points: [number, number, number][]; hole: boolean }[]
  area: number
  perimeter: number
}

/** The two axes of the drawing for each normal: a view against the normal, right-handed. */
export const SECTION_AXES = { x: [1, 2], y: [2, 0], z: [0, 1] } as const

/** Exact outlines of the visible bodies in an axis plane, computed on their display meshes. */
export function sectionScene(meshes: readonly SectionSource[], axis: 'x' | 'y' | 'z', at: number): SceneSection {
  const normal = [0, 1, 2].map(index => ('xyz'[index] === axis ? 1 : 0))
  const [i, j] = SECTION_AXES[axis]
  return {
    bodies: meshes.map(source => {
      const { positions, indices } = flattenGroupGeometry([source])
      let cut: PlaneSection
      try {
        cut = callGeometryRust<PlaneSection>('mesh_tool', {
          tool: 'section',
          mesh: { positions, indices },
          origin: normal.map(x => x * at),
          normal,
        })
      } catch {
        return null
      }
      return {
        outlines: cut.contours.map(({ points, hole }) => ({ hole, points: points.map(p => [p[i], p[j]]) })),
        areaMm2: cut.area,
        perimeterMm: cut.perimeter,
      }
    }),
  }
}

const finite = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value)

export function validSceneSection(job: { bodies: number }, value: unknown): boolean {
  const { bodies } = (value ?? {}) as SceneSection
  return (
    Array.isArray(bodies) &&
    bodies.length === job.bodies &&
    bodies.every(
      body =>
        body === null ||
        (finite(body.areaMm2) &&
          finite(body.perimeterMm) &&
          Array.isArray(body.outlines) &&
          body.outlines.every(
            ({ points, hole }) =>
              typeof hole === 'boolean' &&
              Array.isArray(points) &&
              points.every(p => p.length === 2 && p.every(finite)),
          )),
    )
  )
}
