import { nearestMeshTriangle } from '../forma/paletteKernel.mjs'
import type { OrbitCamera } from './directModelingTools'
import type { Point2 } from './directModeling'

export interface PickCandidate {
  id: string
  mesh: { positions: ArrayLike<number>; indices: ArrayLike<number> }
}

export interface PickHit {
  id: string
  triangle: number
  distance: number
}

/** Orthographic viewport ray against every candidate triangle; nearest hit wins. */
export function pickDirectMesh(
  p: Point2,
  camera: OrbitCamera,
  candidates: Iterable<PickCandidate>,
): { id: string; triangle: number } | null {
  const hit = pickDirectMeshHits(p, camera, candidates)[0]
  return hit ? { id: hit.id, triangle: hit.triangle } : null
}

/** Every candidate under the ray, one hit per object (its nearest triangle), sorted front to back. */
export function pickDirectMeshHits(p: Point2, camera: OrbitCamera, candidates: Iterable<PickCandidate>): PickHit[] {
  const hits: PickHit[] = []
  for (const body of candidates) {
    const best = nearestMeshTriangle(p, camera, body.mesh)
    if (best) hits.push({ id: body.id, ...best })
  }
  return hits.sort((a, b) => a.distance - b.distance || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))
}

/**
 * Cycling among overlapping objects (roadmap C6): a repeated click at the same spot, or an
 * Alt+click, selects the next hit by depth; a click elsewhere starts again at the front.
 */
export class PickCycle {
  private last: { point: Point2; ids: string; index: number } | null = null
  constructor(private readonly tolerance = 4) {}

  choose(point: Point2, hits: readonly PickHit[], options: { cycle?: boolean } = {}): PickHit | null {
    if (!hits.length) {
      this.last = null
      return null
    }
    const ids = hits.map(h => h.id).join('\n')
    const near =
      !!this.last &&
      this.last.ids === ids &&
      Math.hypot(point[0] - this.last.point[0], point[1] - this.last.point[1]) <= this.tolerance
    const index = near || (options.cycle && this.last?.ids === ids) ? (this.last!.index + 1) % hits.length : 0
    this.last = { point, ids, index }
    return hits[index]!
  }

  /** Pin an explicit choice (from the candidate list) so the next repeated click continues after it. */
  pin(point: Point2, hits: readonly PickHit[], id: string): void {
    const index = hits.findIndex(h => h.id === id)
    this.last = index < 0 ? null : { point, ids: hits.map(h => h.id).join('\n'), index }
  }

  reset(): void {
    this.last = null
  }
}

export * from './persistentFaceSelection'
