/**
 * Named parts of one native geometry snapshot: faces, edges and control
 * points, with the lineage of the names. They are read once per revision and
 * kept next to the snapshot they describe.
 */
import {
  topoIdFromText,
  type DurableTopologySnapshot,
  type NativeControlPointReference,
  type NativeEdgeReference,
  type SelectionTransfer,
  type TopoId,
} from './topologyLineage'
import type { NativeGeometryArtifact } from './nativeGeometry'

/** Kinds of geometry with parts that can be shown and chosen. */
const KINDS: readonly NativeGeometryArtifact['kind'][] = ['brep', 'surface', 'patches', 'subdivision']
export const hasNativeParts = (geometry: Pick<NativeGeometryArtifact, 'kind'> | undefined) =>
  !!geometry && KINDS.includes(geometry.kind)

export interface NativeEdges {
  readonly names: readonly TopoId[]
  /** First point of every edge; one more entry closes the last edge. */
  readonly starts: Uint32Array
  /** Points along the edges, three coordinates each. */
  readonly points: Float64Array
  /** Centre and radius of a ball around every edge. */
  readonly balls: Float64Array
  /** The two faces beside every edge; -1 where there is none. */
  readonly faces: Int32Array
  /** Largest distance of a line from its curve, in millimetres. */
  readonly deviation: number
}

export interface ControlNets {
  /** Name of the face, patch or cage every net belongs to. */
  readonly owners: readonly TopoId[]
  /** Face number of every net in the display mesh; -1 for a cage of all faces. */
  readonly faces: Int32Array
  /** Points in one row of every net; 0 for a cage, which has no rows. */
  readonly columns: Uint32Array
  /** First point of every net; one more entry closes the last net. */
  readonly starts: Uint32Array
  readonly points: Float64Array
  readonly weights: Float64Array
  /** First pair of `links` of every net; one more entry closes the last net. */
  readonly linkStarts: Uint32Array
  /** Pairs of points joined by a line of a net. */
  readonly links: Uint32Array
}

export interface NativeTopology {
  /** Revision of the snapshot these parts belong to. */
  readonly revision: string
  /** Names of the faces, numbered like `faceIds` of the display mesh. */
  readonly faces: readonly TopoId[]
  readonly edges: NativeEdges
  readonly nets: ControlNets
  readonly lineage: DurableTopologySnapshot | null
}

/** A named part under the pointer or in the selection. */
export type NativePart =
  | { readonly kind: 'edge'; readonly index: number; readonly reference: NativeEdgeReference; readonly length: number }
  | {
      readonly kind: 'control-point'
      readonly index: number
      readonly reference: NativeControlPointReference
      readonly weight: number
      /** Row and column in the net, counted from one; null in a cage. */
      readonly place: readonly [number, number] | null
    }

export type NativePartKind = 'face' | NativePart['kind']

/** Whether a snapshot has such parts; only faces that are joined to a body have named edges. */
export const hasNativePart = (geometry: Pick<NativeGeometryArtifact, 'kind'> | undefined, part: NativePart['kind']) =>
  part === 'edge' ? geometry?.kind === 'brep' : hasNativeParts(geometry)

/** The net a control point belongs to. */
export function netOfPoint(nets: ControlNets, point: number): number {
  let low = 0
  let high = nets.owners.length - 1
  while (low < high) {
    const middle = (low + high + 1) >>> 1
    if (nets.starts[middle]! <= point) low = middle
    else high = middle - 1
  }
  return low
}

/** A control point is named by its net and its place there. */
export function controlPointName(nets: ControlNets, point: number): TopoId {
  const net = netOfPoint(nets, point)
  return topoIdFromText(`${nets.owners[net]}\n${point - nets.starts[net]!}`, 'control-point')
}

/** Parents and children of the names in one lineage. */
class Relatives {
  private readonly children = new Map<TopoId, TopoId[]>()
  private readonly parents = new Map<TopoId, TopoId[]>()

  constructor(lineage: DurableTopologySnapshot | null) {
    const join = (map: Map<TopoId, TopoId[]>, from: TopoId, to: TopoId) => {
      const known = map.get(from)
      if (known) known.push(to)
      else map.set(from, [to])
    }
    for (const change of lineage?.changes ?? [])
      for (const parent of change.parents)
        for (const child of change.children)
          if (parent !== child) {
            join(this.children, parent, child)
            join(this.parents, child, parent)
          }
  }

  /** The listed names and everything made of them, as far as it is present. */
  descendants(names: Iterable<TopoId>, present: ReadonlySet<TopoId>): TopoId[] {
    const seen = new Set(names)
    for (const name of seen) for (const child of this.children.get(name) ?? []) seen.add(child)
    return [...seen].filter(name => present.has(name))
  }

  sources(names: Iterable<TopoId>): TopoId[] {
    return [...names].flatMap(name => this.parents.get(name) ?? [])
  }
}

/**
 * Finds a named part in another revision of the same object. The name itself,
 * then what became of it, then what became of its nearest common ancestors.
 * Several answers are left to the user; closeness in space is never an answer.
 */
export class NativeTopologyFollower {
  private readonly before: Relatives
  private readonly after: Relatives
  private readonly faces: ReadonlySet<TopoId>
  private readonly edges: ReadonlySet<TopoId>

  constructor(
    private readonly from: NativeTopology,
    private readonly to: NativeTopology,
  ) {
    this.before = new Relatives(from.lineage)
    this.after = new Relatives(to.lineage)
    this.faces = new Set(to.faces)
    this.edges = new Set(to.edges.names)
  }

  face(index: number): SelectionTransfer {
    const name = this.from.faces[index]
    return name === undefined ? { status: 'lost' } : this.follow(name, this.faces)
  }

  /** An edge without a history of its own is the edge between the same two faces. */
  edge(index: number): SelectionTransfer {
    const name = this.from.edges.names[index]
    if (name === undefined) return { status: 'lost' }
    const direct = this.follow(name, this.edges)
    if (direct.status !== 'lost') return direct
    const [left, right] = [0, 1].map(side => {
      const face = this.from.edges.faces[index * 2 + side]!
      return new Set(face < 0 ? [] : transferred(this.face(face)))
    })
    if (!left!.size || !right!.size) return direct
    const { names, faces } = this.to.edges
    const between = names.filter((_, edge) => {
      const [a, b] = [0, 1].map(side => this.to.faces[faces[edge * 2 + side]!])
      if (a === undefined || b === undefined) return false
      return (left!.has(a) && right!.has(b)) || (left!.has(b) && right!.has(a))
    })
    return outcome(between)
  }

  /** A control point keeps its place while its net keeps its size. */
  controlPoint(point: number): number | null {
    const [mine, other] = [this.from.nets, this.to.nets]
    const net = netOfPoint(mine, point)
    const owner = mine.owners[net]
    if (owner === undefined) return null
    const found = transferred(this.follow(owner, new Set(other.owners)))
    if (found.length !== 1) return null
    const next = other.owners.indexOf(found[0]!)
    const size = (nets: ControlNets, at: number) => nets.starts[at + 1]! - nets.starts[at]!
    if (size(mine, net) !== size(other, next) || mine.columns[net] !== other.columns[next]) return null
    return other.starts[next]! + point - mine.starts[net]!
  }

  private follow(name: TopoId, present: ReadonlySet<TopoId>): SelectionTransfer {
    if (present.has(name)) return { status: 'persistent', id: name }
    const seen = new Set<TopoId>()
    let generation = [name]
    while (generation.length) {
      const found = this.after.descendants(generation, present)
      if (found.length) return outcome(found)
      for (const one of generation) seen.add(one)
      generation = this.before.sources(generation).filter(source => !seen.has(source))
    }
    return { status: 'lost' }
  }
}

function outcome(ids: readonly TopoId[]): SelectionTransfer {
  if (!ids.length) return { status: 'lost' }
  return ids.length === 1 ? { status: 'followed', id: ids[0]! } : { status: 'confirmation-required', ids }
}

/** Every name a transfer allows. */
export function transferred(transfer: SelectionTransfer): readonly TopoId[] {
  if (transfer.status === 'lost') return []
  return 'ids' in transfer ? transfer.ids : [transfer.id]
}
