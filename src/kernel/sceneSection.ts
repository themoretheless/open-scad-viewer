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

/** Drawing coordinates from those of the kernel's plane with the same normal. */
const FROM_PLANE = {
  x: ([a, b]) => [-b, a],
  y: ([a, b]) => [-a, -b],
  z: ([a, b]) => [-b, a],
} satisfies Record<string, (point: [number, number]) => [number, number]>

/** Outlines of the bodies seen along an axis: the exact union of the projected triangles. */
export function silhouetteScene(meshes: readonly SectionSource[], axis: 'x' | 'y' | 'z'): SceneSection {
  return {
    bodies: meshes.map(source => {
      const { positions, indices } = flattenGroupGeometry([source])
      const rings = callGeometryRust<[number, number][][]>('mesh_tool', {
        tool: 'projection',
        mesh: { positions, indices },
        origin: [0, 0, 0],
        normal: [0, 1, 2].map(index => ('xyz'[index] === axis ? 1 : 0)),
      })
      let areaMm2 = 0
      let perimeterMm = 0
      const outlines = rings.map(ring => {
        let area = 0
        ring.forEach(([x, y], index) => {
          const [nextX, nextY] = ring[(index + 1) % ring.length]!
          area += (x * nextY - nextX * y) / 2
          perimeterMm += Math.hypot(nextX - x, nextY - y)
        })
        areaMm2 += area
        return { points: ring.map(FROM_PLANE[axis]), hole: area < 0 }
      })
      return { outlines, areaMm2, perimeterMm }
    }),
  }
}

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
