import { describe, expect, it } from 'vitest'
import type { NativeGeometryArtifact } from '../src/core/nativeGeometry'
import { NativeTopologyFollower, controlPointName, netOfPoint, transferred } from '../src/core/nativeTopology'
import type { NativeTopology } from '../src/core/nativeTopology'
import { TopologyLineage, topoIdFromText, type TopoId } from '../src/core/topologyLineage'
import { nativeTopologyBuffers, readNativeTopology } from '../src/kernel/nativeTopologyReader'
import { buildTextNurbsScene } from '../src/language/rushFrontendScene'

type Nodes = readonly Record<string, unknown>[]

async function artifact(nodes: Nodes, root: string): Promise<NativeGeometryArtifact> {
  const document = { language: 'rush/nurbs-1', units: 'mm', parameters: [], nodes, root }
  return (await buildTextNurbsScene(document, 'preview')).meshes[0]!.nativeGeometry!
}

const box = { id: 'box', op: 'brep_box', min: [0, 0, 0], max: [20, 30, 5] }
const drilled = (radius: number) => [
  box,
  { id: 'pin', op: 'brep_cylinder', radius, height: 9 },
  {
    id: 'moved',
    op: 'transform',
    input: 'pin',
    matrix: [
      [1, 0, 0, 10],
      [0, 1, 0, 10],
      [0, 0, 1, -2],
      [0, 0, 0, 1],
    ],
  },
  { id: 'part', op: 'brep_boolean', inputs: ['box', 'moved'], operation: 'difference' },
]

/** The face of the drilled plate that faces up. */
const topFace = (source: NativeGeometryArtifact) =>
  (
    JSON.parse(source.geometryJson) as { geometry: { faces: { surface: { controlPoints: number[][][] } }[] } }
  ).geometry.faces.findIndex(({ surface }) => surface.controlPoints.flat().every(point => point[2] === 5))

describe('named parts of a native snapshot', () => {
  it('reads the edges of a solid with the faces beside them', async () => {
    const source = await artifact([box], 'box')
    const { faces, edges, nets, revision } = readNativeTopology(source)!
    expect(revision).toBe(source.revision)
    expect(faces).toHaveLength(6)
    expect(new Set(edges.names).size).toBe(12)
    expect(edges.starts).toHaveLength(13)
    // Straight edges need no points between their ends.
    expect(edges.points).toHaveLength(12 * 2 * 3)
    for (let edge = 0; edge < 12; edge++) {
      const [left, right] = edges.faces.subarray(edge * 2, edge * 2 + 2)
      expect(left).not.toBe(right)
      expect(Math.min(left!, right!)).toBeGreaterThanOrEqual(0)
      const [a, b] = [edges.points.slice(edge * 6, edge * 6 + 3), edges.points.slice(edge * 6 + 3, edge * 6 + 6)]
      const [x, y, z, radius] = edges.balls.slice(edge * 4, edge * 4 + 4)
      expect(Math.hypot(...a.map((value, axis) => value - b[axis]!)) / 2).toBeCloseTo(radius!, 12)
      expect([x, y, z]).toEqual([...a].map((value, axis) => (value + b[axis]!) / 2))
    }
    expect(nets.owners).toEqual(faces)
    expect([...nets.faces]).toEqual([0, 1, 2, 3, 4, 5])
    expect(nets.weights).toHaveLength(24)
    // Every face has a net of two by two points with four sides.
    expect([...nets.linkStarts]).toEqual([0, 4, 8, 12, 16, 20, 24])
  })

  it('keeps the lines of curved edges close to their curves', async () => {
    const source = await artifact(drilled(3), 'part')
    const { edges } = readNativeTopology(source)!
    const rim: number[] = []
    for (let edge = 0; edge < edges.names.length; edge++) {
      const count = edges.starts[edge + 1]! - edges.starts[edge]!
      if (count === 2) continue
      for (let at = edges.starts[edge]!; at < edges.starts[edge + 1]!; at++)
        rim.push(Math.hypot(edges.points[at * 3]! - 10, edges.points[at * 3 + 1]! - 10))
    }
    expect(rim.length).toBeGreaterThan(20)
    for (const radius of rim) expect(radius).toBeCloseTo(3, 9)
    expect(edges.deviation).toBeLessThan(0.01)
  })

  it('names the control points of surfaces and cages by their place', async () => {
    const patch = {
      id: 'patch',
      op: 'surface',
      degree_u: 1,
      degree_v: 2,
      knots_u: [0, 0, 1, 1],
      knots_v: [0, 0, 0, 1, 1, 1],
      control_points: [
        [
          [0, 0, 0],
          [0, 5, 2],
          [0, 10, 0],
        ],
        [
          [10, 0, 0],
          [10, 5, 2],
          [10, 10, 0],
        ],
      ],
      weights: [
        [1, 2, 1],
        [1, 1, 1],
      ],
    }
    const { nets, edges, lineage } = readNativeTopology(await artifact([patch], 'patch'))!
    expect([nets.owners.length, nets.columns[0], nets.weights.length, edges.names.length]).toEqual([1, 3, 6, 0])
    expect([...nets.points.slice(3, 6)]).toEqual([0, 5, 2])
    expect(nets.weights[1]).toBe(2)
    expect(nets.links).toHaveLength(7 * 2)
    expect(lineage).toBeNull()
    expect(netOfPoint(nets, 5)).toBe(0)
    expect(new Set([0, 1, 2, 3, 4, 5].map(point => controlPointName(nets, point))).size).toBe(6)
    // A moved point changes the revision, and the names stay.
    const moved = structuredClone(patch)
    moved.control_points[0]![1]![2] = 7
    const other = readNativeTopology(await artifact([moved], 'patch'))!
    expect(controlPointName(other.nets, 4)).toBe(controlPointName(nets, 4))
  })

  it('hands over buffers that a worker can move', async () => {
    const topology = readNativeTopology(await artifact([box], 'box'))!
    const buffers = nativeTopologyBuffers(topology)
    expect(new Set(buffers).size).toBe(buffers.length)
    const moved = structuredClone(topology, { transfer: buffers })
    expect(moved.edges.points).toHaveLength(72)
    expect(topology.edges.points).toHaveLength(0)
  })

  it('has nothing to say about geometry without parts', async () => {
    const source = await artifact([box], 'box')
    expect(readNativeTopology({ ...source, kind: 'sdf' })).toBeNull()
  })
})

const face = (name: string) => topoIdFromText(name, 'face')
const edge = (name: string) => topoIdFromText(name, 'edge')

/** A body of named faces and of edges between them, with a history. */
function body(
  faces: readonly TopoId[],
  edges: readonly (readonly [TopoId, number, number])[],
  history: (lineage: TopologyLineage) => void = () => {},
): NativeTopology {
  const lineage = new TopologyLineage()
  history(lineage)
  const counts = faces.map(() => 4)
  return {
    revision: 'r',
    faces,
    edges: {
      names: edges.map(([name]) => name),
      starts: new Uint32Array(edges.length + 1),
      points: new Float64Array(0),
      balls: new Float64Array(edges.length * 4),
      faces: new Int32Array(edges.flatMap(([, left, right]) => [left, right])),
      deviation: 0,
    },
    nets: {
      owners: faces,
      faces: new Int32Array(faces.map((_, index) => index)),
      columns: new Uint32Array(faces.map(() => 2)),
      starts: new Uint32Array([0, ...counts.map((_, index) => (index + 1) * 4)]),
      points: new Float64Array(faces.length * 12),
      weights: new Float64Array(faces.length * 4),
      linkStarts: new Uint32Array(faces.length + 1),
      links: new Uint32Array(0),
    },
    lineage: lineage.snapshot(),
  }
}

describe('a chosen part in the next revision', () => {
  const [stock, cap, wall, wider] = ['stock', 'cap', 'wall', 'wider'].map(face) as [TopoId, TopoId, TopoId, TopoId]
  const before = body([cap, wall], [[edge('rim'), 0, 1]], lineage => {
    lineage.introduce(stock, 'face')
    lineage.persist(stock, cap)
  })

  it('stays the same part while its name is there', () => {
    const follower = new NativeTopologyFollower(before, body([wall, cap], [[edge('rim'), 0, 1]]))
    expect(follower.face(0)).toEqual({ status: 'persistent', id: cap })
    expect(follower.edge(0)).toEqual({ status: 'persistent', id: edge('rim') })
    expect(follower.controlPoint(1)).toBe(5)
    expect(follower.face(7)).toEqual({ status: 'lost' })
  })

  it('is found by the source both revisions were made of', () => {
    const after = body([wider, wall], [[edge('new rim'), 0, 1]], lineage => {
      lineage.introduce(stock, 'face')
      lineage.persist(stock, wider)
    })
    const follower = new NativeTopologyFollower(before, after)
    expect(follower.face(0)).toEqual({ status: 'followed', id: wider })
    // The edge has no history, but it is the only one between the two faces.
    expect(follower.edge(0)).toEqual({ status: 'followed', id: edge('new rim') })
    expect(follower.controlPoint(3)).toBe(3)
  })

  it('asks when a part became several', () => {
    const after = body(
      [cap, wider, wall],
      [
        [edge('first'), 0, 2],
        [edge('second'), 1, 2],
      ],
      lineage => {
        lineage.introduce(stock, 'face')
        lineage.split(stock, [cap, wider])
      },
    )
    const other = body([face('old cap'), wall], [[edge('rim'), 0, 1]], lineage => {
      lineage.introduce(stock, 'face')
      lineage.persist(stock, face('old cap'))
    })
    const follower = new NativeTopologyFollower(other, after)
    expect(follower.face(0)).toEqual({ status: 'confirmation-required', ids: [cap, wider] })
    expect(new Set(transferred(follower.edge(0)))).toEqual(new Set([edge('first'), edge('second')]))
    expect(follower.controlPoint(0)).toBeNull()
  })

  it('is lost without a common source, however close another part is', () => {
    const follower = new NativeTopologyFollower(before, body([wider], []))
    expect(follower.face(0)).toEqual({ status: 'lost' })
    expect(follower.edge(0)).toEqual({ status: 'lost' })
    expect(follower.controlPoint(0)).toBeNull()
  })

  it('loses a control point when the net has another size', () => {
    const after = body([cap, wall], [])
    const { nets } = after
    const smaller = { ...after, nets: { ...nets, columns: new Uint32Array([1, 2]) } }
    expect(new NativeTopologyFollower(before, smaller).controlPoint(0)).toBeNull()
    expect(new NativeTopologyFollower(before, smaller).controlPoint(5)).toBe(5)
  })

  it('follows a face of a drilled plate when the drill changes', async () => {
    const [first, second] = [await artifact(drilled(3), 'part'), await artifact(drilled(4), 'part')]
    const [from, to] = [readNativeTopology(first)!, readNativeTopology(second)!]
    const [old, next] = [topFace(first), topFace(second)]
    expect(from.faces[old]).not.toBe(to.faces[next])
    const follower = new NativeTopologyFollower(from, to)
    expect(follower.face(old)).toEqual({ status: 'followed', id: to.faces[next] })
    // The outer edges are untouched, the rims of the hole are new geometry.
    const known = from.edges.names.map((_, index) => follower.edge(index).status)
    expect(known.filter(status => status === 'persistent')).toHaveLength(12)
  })
})
