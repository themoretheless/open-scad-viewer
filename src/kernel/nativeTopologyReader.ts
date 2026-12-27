/**
 * Reads the named parts of a native geometry snapshot: faces, edge lines,
 * control nets and lineage. Runs in the display level worker, away from the
 * interface; the snapshot itself was checked when the scene was published.
 */
import { hasNativeParts, type ControlNets, type NativeEdges, type NativeTopology } from '../core/nativeTopology'
import { constructionChanges, type ConstructedBody } from '../core/constructedParts'
import type { NativeGeometryArtifact } from '../core/nativeGeometry'
import {
  TopologyLineage,
  topoIdFromText,
  type DurableTopologySnapshot,
  type RustChangeSet,
  type TopologyChange,
  type TopoId,
} from '../core/topologyLineage'
import { edgeChords, type NurbsBrep } from './geometry/brep'
import type { NurbsSurfaceSet } from './geometry/reconstruction'
import type { SubdivisionCage } from './geometry/subdivision'
import { callGeometryRust } from './geometry/kernel'
import type { NurbsSurface } from './nurbsSurface'

/** What the reader needs of a snapshot. */
export type NativeTopologySource = Pick<NativeGeometryArtifact, 'kind' | 'nodeId' | 'revision' | 'geometryJson'>

/** Allowed distance of an edge line from its curve, per unit of the body's size. */
const EDGE_PRECISION = 1e-4
/** Coarser lines are tried this many times when there are too many points. */
const EDGE_ATTEMPTS = 3
/** Names that stayed the same or appeared from nothing say nothing about descent. */
const DESCENT = new Set(['modified', 'split', 'merge', 'deleted'])

export function readNativeTopology(source: NativeTopologySource): NativeTopology | null {
  if (!hasNativeParts(source)) return null
  const { geometry, construction } = snapshotData(source.geometryJson)
  if (source.kind === 'brep') return brepTopology(geometry as NurbsBrep, source, construction)
  const name = (index: number) => topoIdFromText(`${source.nodeId}\n${index}`, 'face')
  const nets = new NetWriter()
  const faces: TopoId[] = []
  if (source.kind === 'subdivision') {
    const cage = geometry as SubdivisionCage
    faces.push(...cage.faces.map((_, index) => name(index)))
    nets.cage(topoIdFromText(source.nodeId, 'body'), cage)
  } else {
    const set = geometry as NurbsSurfaceSet
    const patches = source.kind === 'surface' ? [geometry as NurbsSurface] : set.patches
    patches.forEach((patch, index) => {
      faces.push(name(index))
      nets.surface(name(index), index, patch)
    })
  }
  return { revision: source.revision, faces, edges: noEdges(), nets: nets.finish(), lineage: null }
}

interface SnapshotData {
  readonly encoding?: unknown
  readonly geometry?: unknown
  readonly construction?: readonly ConstructedBody[]
}

function snapshotData(geometryJson: string): SnapshotData {
  let data = JSON.parse(geometryJson) as SnapshotData
  if (data.encoding === 'native-deflate-json/1' || data.encoding === 'native-brotli-json/1')
    data = JSON.parse(callGeometryRust<string>('native_geometry_snapshot_unpack', { snapshot: data })) as typeof data
  if (!data.geometry) throw new Error('The snapshot carries no geometry')
  return data
}

function brepTopology(
  model: NurbsBrep,
  source: NativeTopologySource,
  construction: readonly ConstructedBody[] = [],
): NativeTopology {
  const names = (kind: 'face' | 'edge', known: readonly TopoId[] | undefined, count: number) =>
    known?.length === count
      ? known
      : Array.from({ length: count }, (_, index) => topoIdFromText(`${source.revision}\n${index}`, kind))
  const faces = names('face', model.topologyIds?.faces, model.faces.length)
  const edges = names('edge', model.topologyIds?.edges, model.edges.length)
  const nets = new NetWriter()
  model.faces.forEach((face, index) => nets.surface(faces[index]!, index, face.surface))
  return {
    revision: source.revision,
    faces,
    edges: brepEdges(model, edges),
    nets: nets.finish(),
    lineage: descent(model.topologyIds?.changeSet, constructionChanges(construction, { faces, edges })),
  }
}

const noEdges = (): NativeEdges => ({
  names: [],
  starts: new Uint32Array(1),
  points: new Float64Array(0),
  balls: new Float64Array(0),
  faces: new Int32Array(0),
  deviation: 0,
})

function brepEdges(model: NurbsBrep, names: readonly TopoId[]): NativeEdges {
  if (!model.edges.length) return noEdges()
  const faces = new Int32Array(model.edges.length * 2).fill(-1)
  model.faces.forEach((face, index) => {
    for (const loop of [face.outer, ...face.holes])
      for (const { edge } of model.loops[loop]!.coedges) {
        const at = faces[edge * 2] === -1 ? edge * 2 : edge * 2 + 1
        faces[at] = index
      }
  })
  const { lines, deviation } = edgeLines(model)
  const starts = new Uint32Array(lines.length + 1)
  lines.forEach((line, index) => (starts[index + 1] = starts[index]! + line.length))
  const balls = new Float64Array(lines.flatMap(ballAround))
  return { names, starts, points: new Float64Array(lines.flat(2)), balls, faces, deviation }
}

/** Centre of the box around a line and the distance to its farthest point. */
function ballAround(line: readonly (readonly number[])[]): number[] {
  const middle = [0, 1, 2].map(axis => {
    const values = line.map(point => point[axis]!)
    return line.length ? (Math.min(...values) + Math.max(...values)) / 2 : 0
  })
  const reach = line.map(point => Math.hypot(...point.map((value, axis) => value - middle[axis]!)))
  return [...middle, Math.max(0, ...reach)]
}

function edgeLines(model: NurbsBrep) {
  let tolerance = Math.max(bodySize(model) * EDGE_PRECISION, Number.EPSILON)
  for (let attempt = 1; ; attempt++) {
    try {
      const report = edgeChords(model, tolerance, { includePoints: true })
      const lines = report.polylines!.map((line, index) => (model.edges[index]!.degenerate ? [] : line))
      return { lines, deviation: report.maximumErrorMm }
    } catch (error) {
      if (attempt === EDGE_ATTEMPTS) throw error
      tolerance *= 10
    }
  }
}

/** Diagonal of the box around the control points of the edges. */
function bodySize(model: NurbsBrep): number {
  const low = [Infinity, Infinity, Infinity]
  const high = [-Infinity, -Infinity, -Infinity]
  for (const edge of model.edges)
    for (const point of edge.curve.controlPoints)
      for (let axis = 0; axis < 3; axis++) {
        low[axis] = Math.min(low[axis]!, point[axis]!)
        high[axis] = Math.max(high[axis]!, point[axis]!)
      }
  return Math.hypot(...high.map((value, axis) => value - low[axis]!))
}

/** The changes that say what became of what, from the kernel and from the steps of the program. */
function descent(
  changeSet: RustChangeSet | undefined,
  construction: readonly TopologyChange[],
): DurableTopologySnapshot | null {
  const recorded = changeSet?.changes.filter(change => DESCENT.has(change.kind)) ?? []
  const changes = [...recorded, ...construction]
  if (!changes.length) return null
  const nodes = new Map(
    changes.flatMap(change => [...change.parents, ...change.children].map(id => [id, change.topoKind] as const)),
  )
  const lineage = new TopologyLineage()
  lineage.applyChangeSet({ schema: 1, nodes: [...nodes].map(([id, kind]) => ({ id, kind })), changes })
  return lineage.snapshot()
}

class NetWriter {
  private readonly owners: TopoId[] = []
  private readonly faces: number[] = []
  private readonly columns: number[] = []
  private readonly starts = [0]
  private readonly points: number[] = []
  private readonly weights: number[] = []
  private readonly linkStarts = [0]
  private readonly links: number[] = []

  /** Rows run along u, columns along v; every point is joined to its neighbours. */
  surface(owner: TopoId, face: number, surface: NurbsSurface) {
    const rows = surface.controlPoints
    const columns = rows[0]?.length ?? 0
    const first = this.weights.length
    rows.forEach((row, u) =>
      row.forEach((point, v) => {
        const at = first + u * columns + v
        this.points.push(point[0]!, point[1]!, point[2]!)
        this.weights.push(surface.weights[u]![v]!)
        if (v) this.links.push(at - 1, at)
        if (u) this.links.push(at - columns, at)
      }),
    )
    this.close(owner, face, columns)
  }

  cage(owner: TopoId, cage: SubdivisionCage) {
    const first = this.weights.length
    const count = cage.vertices.length
    for (const point of cage.vertices) {
      this.points.push(point[0]!, point[1]!, point[2]!)
      this.weights.push(1)
    }
    const sides = new Set<number>()
    for (const face of cage.faces)
      face.forEach((from, index) => {
        const to = face[(index + 1) % face.length]!
        const [low, high] = from < to ? [from, to] : [to, from]
        if (sides.has(low * count + high)) return
        sides.add(low * count + high)
        this.links.push(first + low, first + high)
      })
    this.close(owner, -1, 0)
  }

  finish(): ControlNets {
    return {
      owners: this.owners,
      faces: new Int32Array(this.faces),
      columns: new Uint32Array(this.columns),
      starts: new Uint32Array(this.starts),
      points: new Float64Array(this.points),
      weights: new Float64Array(this.weights),
      linkStarts: new Uint32Array(this.linkStarts),
      links: new Uint32Array(this.links),
    }
  }

  private close(owner: TopoId, face: number, columns: number) {
    this.owners.push(owner)
    this.faces.push(face)
    this.columns.push(columns)
    this.starts.push(this.weights.length)
    this.linkStarts.push(this.links.length / 2)
  }
}

/** Buffers of the answer that can move to the interface without a copy. */
export function nativeTopologyBuffers({ edges, nets }: NativeTopology): ArrayBuffer[] {
  return [
    edges.starts,
    edges.points,
    edges.balls,
    edges.faces,
    nets.faces,
    nets.columns,
    nets.starts,
    nets.points,
    nets.weights,
    nets.linkStarts,
    nets.links,
  ].map(view => view.buffer as ArrayBuffer)
}
