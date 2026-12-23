import { callGeometryRust } from './geometry/kernel'
import { normalizePolygonMesh, type PolygonMesh } from './geometry/polygon'
import type { MeshToolFacts, MeshToolRequest, MeshToolResult } from './meshToolOptions'

interface Buffers {
  positions: number[]
  indices: number[]
}
interface Repaired extends Buffers {
  attributed: (Buffers & { attributes: number[] }) | null
  weldedVertices: number
  removedDegenerateTriangles: number
  removedDuplicateTriangles: number
  flippedTriangles: number
  filledHoles: number
  refusedHoles: number
}
interface Section {
  contours: { points: number[][]; parent: number | null; depth: number; hole: boolean }[]
  area: number
  perimeter: number
}

/** Edges sharper than this count as features of the shape, not as facets of a curved side. */
const SHARP_EDGE_RADIANS = Math.PI / 6
const FLAT_TOLERANCE = { angleRadians: 0.01, distance: 0.001 }

const call = <T>(tool: string, mesh: PolygonMesh, options: object = {}): T =>
  callGeometryRust<T>('mesh_tool', { tool, mesh, ...options })
const shape = (mesh: Buffers): PolygonMesh => normalizePolygonMesh({ positions: mesh.positions, indices: mesh.indices })
const triangles = (mesh: PolygonMesh) => mesh.indices.length / 3

/** The plane across the axis through `at`, in model coordinates. */
function plane(axis: MeshToolRequest['axis'], at: number) {
  const unit = [0, 1, 2].map(index => ('xyz'[index] === axis ? 1 : 0))
  return { origin: unit.map(x => x * at), normal: unit }
}

function describe(mesh: PolygonMesh): MeshToolFacts {
  const quality = call<{ minQuality: number; meanQuality: number; degenerateCount: number }>('quality', mesh)
  const box = call<{ size: [number, number, number] }>('orientedBox', mesh)
  return {
    minQuality: quality.minQuality,
    meanQuality: quality.meanQuality,
    degenerate: quality.degenerateCount,
    sharpEdges: call<unknown[]>('sharpEdges', mesh, { minAngleRadians: SHARP_EDGE_RADIANS }).length,
    flatRegions: call<unknown[]>('flatRegions', mesh, FLAT_TOLERANCE).length,
    boxX: box.size[0],
    boxY: box.size[1],
    boxZ: box.size[2],
  }
}

/** Twice the signed area of a closed outline. */
const doubleArea = (ring: number[][]) =>
  ring.reduce((sum, [x, y], i) => {
    const [nextX, nextY] = ring[(i + 1) % ring.length]!
    return sum + x! * nextY! - nextX! * y!
  }, 0)

/** Weld, reorient and close the mesh. A texture stays on its triangles, seams included. */
function repair(mesh: PolygonMesh, epsilon: number): MeshToolResult {
  const attributes = mesh.uv ? { attributes: mesh.uv, attributeFill: [0, 0] } : {}
  const result = call<Repaired>('repair', mesh, { full: true, epsilon, ...attributes })
  const next = shape(result.attributed ?? result)
  if (result.attributed) next.uv = Float64Array.from(result.attributed.attributes)
  const { weldedVertices, flippedTriangles, filledHoles, refusedHoles } = result
  return {
    meshes: [next],
    facts: {
      trianglesBefore: triangles(mesh),
      trianglesAfter: triangles(next),
      weldedVertices,
      removedTriangles: result.removedDegenerateTriangles + result.removedDuplicateTriangles,
      flippedTriangles,
      filledHoles,
      refusedHoles,
    },
  }
}

/** One mesh tool: the shapes that replace the source (none for an inspection) and what was measured. */
export function runMeshTool(mesh: PolygonMesh, request: MeshToolRequest, other?: PolygonMesh): MeshToolResult {
  const { tool, value, axis } = request
  const changed = (result: Buffers, facts: MeshToolFacts = {}): MeshToolResult => {
    const next = shape(result)
    return { meshes: [next], facts: { trianglesBefore: triangles(mesh), trianglesAfter: triangles(next), ...facts } }
  }
  switch (tool) {
    case 'inspect':
      return { meshes: [], facts: describe(mesh) }
    case 'section': {
      const section = call<Section>('section', mesh, plane(axis, value))
      const holes = section.contours.filter(contour => contour.hole).length
      return {
        meshes: [],
        facts: { contours: section.contours.length, holes, area: section.area, perimeter: section.perimeter },
      }
    }
    case 'projection': {
      const rings = call<number[][][]>('projection', mesh, plane(axis, 0))
      return {
        meshes: [],
        facts: { contours: rings.length, outlineArea: Math.abs(rings.reduce((sum, r) => sum + doubleArea(r), 0)) / 2 },
      }
    }
    case 'repair':
      return repair(mesh, value)
    case 'compare': {
      if (!other) throw new Error('Pick the second object to compare with.')
      const { maxDistance, rmsDistance, areaDelta, volumeDelta } = callGeometryRust<Record<string, number>>(
        'mesh_tool',
        { tool, a: mesh, b: other },
      )
      return { meshes: [], facts: { maxDistance, rmsDistance, areaDelta, volumeDelta } as MeshToolFacts }
    }
    case 'split': {
      if (!other) throw new Error('Pick the object to split by.')
      const { outside, inside, ...facts } = callGeometryRust<
        { outside: Buffers; inside: Buffers } & Record<
          'volume' | 'outsideVolume' | 'insideVolume' | 'volumeLoss',
          number
        >
      >('mesh_tool', { tool, a: mesh, b: other })
      const meshes = [outside, inside].filter(part => part.indices.length).map(shape)
      if (meshes.length < 2) throw new Error('The second object does not cross this one.')
      return { meshes, facts }
    }
    case 'cut': {
      const cut = call<{ positive: Buffers; negative: Buffers; section: Section }>('cut', mesh, plane(axis, value))
      const meshes = [cut.positive, cut.negative].filter(side => side.indices.length).map(shape)
      if (meshes.length < 2) throw new Error('The plane does not cross the object.')
      return { meshes, facts: { area: cut.section.area } }
    }
    case 'decimate': {
      const targetTriangles = Math.max(4, Math.round((triangles(mesh) * value) / 100))
      const result = call<Buffers & { sampledMaxDeviation: number | null }>('decimate', mesh, { targetTriangles })
      return changed(result, result.sampledMaxDeviation === null ? {} : { maxDistance: result.sampledMaxDeviation })
    }
    case 'refine':
      return changed(call('refine', mesh, { scheme: 'loop', levels: value }))
    case 'offset':
      return changed(call('offset', mesh, { distance: value }))
    case 'shell':
      return changed(call('shell', mesh, { thickness: value, inward: true }))
    case 'hull':
    case 'simplifyCoplanar':
      return changed(call(tool, mesh))
  }
}
