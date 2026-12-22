import type { KernelErrorPresentation } from '../../i18n/kernelErrors'

interface TopologyLike {
  readonly faces: readonly { readonly triangles: readonly number[] }[]
  readonly edges: readonly { readonly faces: readonly [number, number] }[]
}

export interface SubshapeSelection {
  readonly faceIndexes: readonly number[]
  readonly edgeIndexes: readonly number[]
}

/** Inspector fields whose refusal concerns the selected edges (fillet, chamfer, corner blend). */
const EDGE_FIELDS = new Set(['radius', 'endRadius', 'size'])
/** Inspector fields whose refusal concerns the selected faces (offset, shell). */
const FACE_FIELDS = new Set(['distance'])

/**
 * Working-mesh triangles of the faces or edges a refusal points at (roadmap C4), so the GPU
 * viewport can tint them instead of the whole body. Edges mark both adjacent faces. Empty
 * when the error is not about a subshape or nothing is selected; the caller then tints the body.
 */
export function invalidSubshapeTriangles(
  presented: Pick<KernelErrorPresentation, 'input' | 'field'>,
  topology: TopologyLike,
  selection: SubshapeSelection,
): number[] {
  const field = presented.field ?? ''
  const byEdge = presented.input === 'edge' || (presented.input === 'field' && EDGE_FIELDS.has(field))
  const byFace = presented.input === 'face' || (presented.input === 'field' && FACE_FIELDS.has(field))
  const faces = new Set<number>()
  if (byEdge)
    for (const index of selection.edgeIndexes) for (const face of topology.edges[index]?.faces ?? []) faces.add(face)
  if (byFace || (byEdge && !faces.size)) for (const index of selection.faceIndexes) faces.add(index)
  return [...faces].flatMap(index => (index >= 0 ? (topology.faces[index]?.triangles ?? []) : []))
}

interface MeshEdges {
  readonly edges: readonly { readonly a: number; readonly b: number }[]
}
type Point = readonly number[]

/**
 * Mesh topology edges lying on the given model edges. A B-rep numbers its edges in its own order,
 * so an index of one list says nothing about the other; the straight ones are matched by their
 * ends. A curved edge has no single mesh edge and is left out.
 */
export function meshEdgesOf(
  modelEdges: readonly { readonly index: number; readonly points: readonly Point[] }[],
  selected: readonly number[],
  topology: MeshEdges,
  positions: ArrayLike<number>,
): number[] {
  const at = (vertex: number, point: Point) =>
    Math.hypot(...[0, 1, 2].map(k => positions[vertex * 3 + k]! - point[k]!)) <= 1e-6
  return selected.flatMap(index => {
    const points = modelEdges.find(edge => edge.index === index)?.points
    if (points?.length !== 2) return []
    const [p, q] = points as [Point, Point]
    const found = topology.edges.findIndex(({ a, b }) => (at(a, p) && at(b, q)) || (at(a, q) && at(b, p)))
    return found < 0 ? [] : [found]
  })
}

/** Edges a refusal names, or the whole selection when it names none of the selected ones. */
export function refusedEdges(error: unknown, selected: readonly number[]): readonly number[] {
  const named =
    error && typeof error === 'object' && 'edges' in error && Array.isArray(error.edges)
      ? (error.edges as unknown[])
      : []
  const refused = selected.filter(edge => named.includes(edge))
  return refused.length ? refused : selected
}

/** Hue of one display triangle: the invalid hue on refused triangles, otherwise the body hue. */
export function subshapeTriangleHue(
  working: number,
  bodyHue: number,
  invalidTriangles: ReadonlySet<number> | undefined,
  invalidHue: number,
): number {
  return invalidTriangles?.has(working) ? invalidHue : bodyHue
}
