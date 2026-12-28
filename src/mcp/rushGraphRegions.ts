import type { MeshData } from '../core/mesh'
import { callGeometryRust } from '../kernel/geometry/kernel'
import type { PreviewMarks } from './rushGraphPreview'
import { MAX_REGION_LIMIT, type ReportedEdge, type ReportedFace } from './rushRegionSchemas'

/** Triangles that differ by less belong to one round wall, as everywhere in the viewer. */
const CREASE_DEGREES = 30

interface KernelRegions {
  faceCount: number
  edgeCount: number
  faces: Omit<ReportedFace, 'id' | 'node_ids'>[]
  edges: (Omit<ReportedEdge, 'id' | 'faces'> & { faces: [number, number] })[]
  faceOf: ArrayLike<number>
  segments: ArrayLike<number>
  edgeOf: ArrayLike<number>
}

export interface RegionReport {
  faces: ReportedFace[]
  edges: ReportedEdge[]
  face_count: number
  edge_count: number
  /** Names of `highlight` that no mesh has. */
  unknown_highlights: string[]
}

/** Which operation made each run of triangles. */
export interface NodeRun {
  mesh: number
  triangle_start: number
  triangle_end: number
  node_id: string | null
}

type RegionMesh = Pick<MeshData, 'vertices' | 'indices' | 'transform'>

/** Exact kernel positions stay in 64 bits, the placement of the mesh is applied here. */
function placed(mesh: RegionMesh): { positions: Float64Array; indices: number[] } {
  const { vertices, transform: m } = mesh
  const positions = new Float64Array(vertices.length / 2)
  for (let from = 0, to = 0; from < vertices.length; from += 6, to += 3) {
    const x = vertices[from]!,
      y = vertices[from + 1]!,
      z = vertices[from + 2]!
    for (let row = 0; row < 3; row++)
      positions[to + row] = m[4 * row]! * x + m[4 * row + 1]! * y + m[4 * row + 2]! * z + m[4 * row + 3]!
  }
  return { positions, indices: Array.from(mesh.indices) }
}

function nodesOfFaces(faceOf: ArrayLike<number>, runs: NodeRun[], count: number): Set<string>[] {
  const nodes = Array.from({ length: count }, () => new Set<string>())
  for (const run of runs) {
    if (run.node_id === null) continue
    for (let t = run.triangle_start; t < Math.min(run.triangle_end, faceOf.length); t++)
      nodes[faceOf[t]!]?.add(run.node_id)
  }
  return nodes
}

/** Faces and edges of the built meshes, largest first in every mesh, and how to draw them. */
export function describeRegions(
  meshes: RegionMesh[],
  runs: NodeRun[],
  limit: number,
  highlight: readonly string[],
): { report: RegionReport; marks: PreviewMarks } {
  const wanted = new Set(highlight)
  const known = new Set<string>()
  const report: RegionReport = { faces: [], edges: [], face_count: 0, edge_count: 0, unknown_highlights: [] }
  const strongTriangles: boolean[] = []
  const lines: PreviewMarks['lines'] = []
  meshes.forEach((mesh, index) => {
    const found = callGeometryRust<KernelRegions>('mesh_regions', {
      mesh: placed(mesh),
      limit: MAX_REGION_LIMIT,
      creaseDegrees: CREASE_DEGREES,
    })
    const faceId = (face: number) => `${index}:f${face + 1}`
    const edgeId = (edge: number) => `${index}:e${edge + 1}`
    for (let face = 0; face < found.faceCount; face++) if (wanted.has(faceId(face))) known.add(faceId(face))
    for (let edge = 0; edge < found.edgeCount; edge++) if (wanted.has(edgeId(edge))) known.add(edgeId(edge))
    const nodes = nodesOfFaces(
      found.faceOf,
      runs.filter(run => run.mesh === index),
      found.faces.length,
    )
    // What was asked for by name is described wherever it stands in the list.
    const chosen = (id: string, place: number) => place < limit || wanted.has(id)
    found.faces.forEach((face, i) => {
      if (chosen(faceId(i), i)) report.faces.push({ id: faceId(i), node_ids: [...nodes[i]!].slice(0, 8), ...face })
    })
    found.edges.forEach((edge, i) => {
      if (chosen(edgeId(i), i))
        report.edges.push({ ...edge, id: edgeId(i), faces: [faceId(edge.faces[0]), faceId(edge.faces[1])] })
    })
    report.face_count += found.faceCount
    report.edge_count += found.edgeCount
    for (let t = 0; t < found.faceOf.length; t++) strongTriangles.push(known.has(faceId(found.faceOf[t]!)))
    for (let i = 0; i < found.edgeOf.length; i++) {
      const at = Array.from({ length: 6 }, (_, k) => found.segments[6 * i + k]!)
      lines.push({
        from: [at[0]!, at[1]!, at[2]!],
        to: [at[3]!, at[4]!, at[5]!],
        strong: known.has(edgeId(found.edgeOf[i]!)),
      })
    }
  })
  report.unknown_highlights = highlight.filter(id => !known.has(id))
  return { report, marks: { strongTriangles, lines } }
}
