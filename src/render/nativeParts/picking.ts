/** Named edges and control points near the pointer. */
import type { NativeTopology } from '../../core/nativeTopology'
import type { Vec3 } from '../../kernel/geometry/math3d'
import { isBoxed } from '../boundingBoxDisplay'
import type { PickHit } from '../rendererContracts'
import type { DepthCandidate } from '../selectionCycling'
import type { GMesh } from '../types'
import { controlPointHit, edgeHit } from './hits'
import type { PointerView, ScreenPlace } from './pointerView'

/** Places closer than this part of the picking radius count as the same; the nearer to the eye wins. */
const SAME_PLACE = 0.2

export interface PartScene {
  readonly meshes: readonly GMesh[]
  readonly isMeshVisible: (index: number) => boolean
  /** Known parts of a body, if it has any. */
  readonly topology: (mesh: GMesh) => NativeTopology | null
}

interface Found {
  readonly mesh: number
  readonly index: number
  readonly place: ScreenPlace
}

const nearestFirst = (a: Found, b: Found) =>
  Math.floor(a.place.distance / SAME_PLACE) - Math.floor(b.place.distance / SAME_PLACE) ||
  a.place.depth - b.place.depth ||
  a.mesh - b.mesh ||
  a.index - b.index

/** A body with its place in the scene and its parts. */
export type PartBody = readonly [mesh: GMesh, index: number, topology: NativeTopology]

/** Bodies of the scene that show their parts. */
export function* partMeshes(scene: PartScene): Generator<PartBody> {
  for (let index = 0; index < scene.meshes.length; index++) {
    const mesh = scene.meshes[index]!
    if (!mesh.nativeGeometry || !scene.isMeshVisible(index) || isBoxed(mesh)) continue
    const topology = scene.topology(mesh)
    if (topology) yield [mesh, index, topology]
  }
}

/**
 * Edges near the pointer, the nearest first. Hidden ones come after the
 * visible ones, so that repeated clicks reach them; alone they are not found.
 */
export function edgesNear(
  scene: PartScene,
  view: PointerView,
  hidden: (point: Vec3, mesh: number) => boolean,
  maximum: number,
): DepthCandidate<PickHit>[] {
  const found: Found[] = []
  for (const [mesh, meshIndex, { edges }] of partMeshes(scene)) {
    const { center, radius } = mesh.worldBounds
    // Points of the edges may lie a little outside of the triangles.
    if (!view.reaches(...center, radius * 1.01)) continue
    const local = view.of(mesh.transform)
    for (let edge = 0; edge < edges.names.length; edge++) {
      const [x, y, z, size] = edges.balls.subarray(edge * 4, edge * 4 + 4)
      if (!local.reaches(x!, y!, z!, size!)) continue
      const place = local.line(edges.points, edges.starts[edge]!, edges.starts[edge + 1]!)
      if (place) found.push({ mesh: meshIndex, index: edge, place })
    }
  }
  found.sort(nearestFirst)
  const visible: DepthCandidate<PickHit>[] = []
  const covered: DepthCandidate<PickHit>[] = []
  for (const { mesh, index, place } of found) {
    if (visible.length >= maximum) break
    const body = scene.meshes[mesh]!
    const hit = edgeHit(body, mesh, scene.topology(body)!, index, place.point)
    if (!hit) continue
    const candidate = { key: `e:${mesh}:${index}`, distance: place.depth, value: hit }
    if (hidden(hit.point, mesh)) covered.push(candidate)
    else visible.push(candidate)
  }
  return visible.length ? [...visible, ...covered].slice(0, maximum) : []
}

/** A net that is on the screen now. */
export interface ShownNet {
  readonly mesh: number
  readonly net: number
}

/** Control points of the shown nets near the pointer, the nearest first. Nothing hides them. */
export function controlPointsNear(
  scene: PartScene,
  view: PointerView,
  shown: readonly ShownNet[],
  maximum: number,
): DepthCandidate<PickHit>[] {
  const found: Found[] = []
  const bodies = new Map(
    [...partMeshes(scene)].map(([mesh, index, { nets }]) => [index, { nets, view: view.of(mesh.transform) }]),
  )
  for (const { mesh, net } of shown) {
    const body = bodies.get(mesh)
    if (!body) continue
    const { nets } = body
    for (let point = nets.starts[net]!; point < nets.starts[net + 1]!; point++) {
      const place = body.view.point(nets.points, point)
      if (place) found.push({ mesh, index: point, place })
    }
  }
  return found
    .sort(nearestFirst)
    .slice(0, maximum)
    .flatMap(({ mesh, index, place }) => {
      const body = scene.meshes[mesh]!
      const hit = controlPointHit(body, mesh, scene.topology(body)!, index)
      return hit ? [{ key: `c:${mesh}:${index}`, distance: place.depth, value: hit }] : []
    })
}
