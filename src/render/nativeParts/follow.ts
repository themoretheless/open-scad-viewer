/** Finds a chosen part of exact geometry again after the model was rebuilt. */
import { NativeTopologyFollower, transferred, type NativeTopology } from '../../core/nativeTopology'
import type { TopoId } from '../../core/topologyLineage'
import { faceHit, sameNativeGeometry, type FaceMesh } from '../nativeFaceSelection'
import type { PickHit } from '../rendererContracts'
import type { GMesh } from '../types'
import { controlPointHit, edgeHit } from './hits'

/** The same part of the same geometry on another mesh, at once. */
export function samePartHit(
  previous: FaceMesh,
  mesh: GMesh,
  meshIndex: number,
  hit: PickHit,
  topology: NativeTopology | null,
): PickHit | null {
  if (!hit.native || !topology || !sameNativeGeometry(previous, mesh)) return null
  const { kind, index } = hit.native
  return kind === 'edge' ? edgeHit(mesh, meshIndex, topology, index) : controlPointHit(mesh, meshIndex, topology, index)
}

/** What a chosen part became in the new geometry; more than one hit asks for a choice. */
export function followHit(
  from: NativeTopology,
  to: NativeTopology,
  mesh: GMesh,
  meshIndex: number,
  hit: PickHit,
): PickHit[] {
  const follower = new NativeTopologyFollower(from, to)
  const all = (names: readonly TopoId[], known: readonly TopoId[], at: (index: number) => PickHit | null) =>
    names.flatMap(name => at(known.indexOf(name)) ?? [])
  if (hit.native?.kind === 'control-point') {
    const point = follower.controlPoint(hit.native.index)
    return point === null ? [] : [controlPointHit(mesh, meshIndex, to, point) ?? []].flat()
  }
  if (hit.native)
    return all(transferred(follower.edge(hit.native.index)), to.edges.names, edge => edgeHit(mesh, meshIndex, to, edge))
  if (hit.faceId === null) return []
  return all(transferred(follower.face(hit.faceId)), to.faces, face => faceHit(mesh, meshIndex, face))
}
