/** Hits on named edges and control points of a body in the viewport. */
import { controlPointName, netOfPoint, type NativeTopology } from '../../core/nativeTopology'
import { nativeControlPointReference, nativeEdgeReference } from '../../core/topologyLineage'
import { transformPoint, type Vec3 } from '../../kernel/geometry/math3d'
import type { PickHit } from '../rendererContracts'
import type { GMesh } from '../types'

export type PartMesh = Pick<GMesh, 'nativeGeometry' | 'transform' | 'provenance'>

/** A part has no triangle, no face and no normal; they stay empty. */
const partHit = (mesh: PartMesh, meshIndex: number, point: Vec3) => ({
  meshIndex,
  triangleIndex: -1,
  faceId: null,
  point: transformPoint(mesh.transform, point),
  normal: [0, 0, 0] as Vec3,
  barycentric: [0, 0, 0] as Vec3,
  source: mesh.provenance[0]?.source ?? null,
  backside: false,
})

const pointAt = (points: Float64Array, index: number): Vec3 => [
  points[index * 3]!,
  points[index * 3 + 1]!,
  points[index * 3 + 2]!,
]

/** Points of an edge in the scene. */
export function edgeLine(mesh: PartMesh, topology: NativeTopology, edge: number): Vec3[] {
  const { starts, points } = topology.edges
  const line: Vec3[] = []
  for (let at = starts[edge]!; at < starts[edge + 1]!; at++)
    line.push(transformPoint(mesh.transform, pointAt(points, at)))
  return line
}

export function edgeHit(
  mesh: PartMesh,
  meshIndex: number,
  topology: NativeTopology,
  edge: number,
  /** Chosen place in the coordinates of the body; the middle of the line without one. */
  place?: Vec3,
): PickHit | null {
  const { names, starts, points } = topology.edges
  const [first, last] = [starts[edge], starts[edge + 1]]
  if (!mesh.nativeGeometry || first === undefined || last === undefined || last - first < 2) return null
  const line = edgeLine(mesh, topology, edge)
  const length = line.slice(1).reduce((sum, point, at) => sum + distance(line[at]!, point), 0)
  return {
    ...partHit(mesh, meshIndex, place ?? pointAt(points, first + ((last - first) >> 1))),
    native: { kind: 'edge', index: edge, length, reference: nativeEdgeReference(mesh.nativeGeometry, names[edge]!) },
  }
}

export function controlPointHit(
  mesh: PartMesh,
  meshIndex: number,
  topology: NativeTopology,
  point: number,
): PickHit | null {
  const { nets } = topology
  const net = netOfPoint(nets, point)
  if (!mesh.nativeGeometry || !(point < (nets.starts[net + 1] ?? 0))) return null
  const columns = nets.columns[net]!
  const place = point - nets.starts[net]!
  return {
    ...partHit(mesh, meshIndex, pointAt(nets.points, point)),
    native: {
      kind: 'control-point',
      index: point,
      weight: nets.weights[point]!,
      place: columns ? [Math.floor(place / columns) + 1, (place % columns) + 1] : null,
      reference: nativeControlPointReference(mesh.nativeGeometry, controlPointName(nets, point)),
    },
  }
}

const distance = (a: Vec3, b: Vec3) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2])
