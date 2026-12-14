import type { NurbsBrep } from './geometry/brep'

const aabbFromPositions = (positions: ArrayLike<number>): [number, number, number, number, number, number] => {
  let minX = positions[0]!,
    maxX = positions[0]!,
    minY = positions[1]!,
    maxY = positions[1]!,
    minZ = positions[2]!,
    maxZ = positions[2]!
  for (let i = 0; i < positions.length; i += 3) {
    const x = positions[i]!,
      y = positions[i + 1]!,
      z = positions[i + 2]!
    if (x < minX) minX = x
    if (x > maxX) maxX = x
    if (y < minY) minY = y
    if (y > maxY) maxY = y
    if (z < minZ) minZ = z
    if (z > maxZ) maxZ = z
  }
  return [minX, maxX, minY, maxY, minZ, maxZ]
}

type Aabb = [number, number, number, number, number, number]
const growAabb = (box: Aabb, p: readonly number[]) => {
  for (let axis = 0; axis < 3; axis++) {
    if (p[axis]! < box[2 * axis]!) box[2 * axis] = p[axis]!
    if (p[axis]! > box[2 * axis + 1]!) box[2 * axis + 1] = p[axis]!
  }
}
/** `inner`: the vertex box (the mesh must reach it); `outer`: the control hull of every
 *  surface and edge curve (positive rational weights keep the geometry inside it). */
const aabbFromBrep = (brep: NurbsBrep): { inner: Aabb; outer: Aabb } => {
  if (!brep.vertices.length) throw new Error('B-rep vertices are required for mesh correspondence.')
  const inner: Aabb = [Infinity, -Infinity, Infinity, -Infinity, Infinity, -Infinity]
  for (const vertex of brep.vertices) growAabb(inner, vertex.point)
  const outer: Aabb = [...inner]
  for (const edge of brep.edges) for (const p of edge.curve.controlPoints) growAabb(outer, p)
  for (const face of brep.faces) for (const row of face.surface.controlPoints) for (const p of row) growAabb(outer, p)
  return { inner, outer }
}

export function assertBrepMeshBounds(brep: NurbsBrep, positions: ArrayLike<number>) {
  const meshAabb = aabbFromPositions(positions)
  const { inner, outer } = aabbFromBrep(brep)
  const diag = Math.hypot(outer[1] - outer[0], outer[3] - outer[2], outer[5] - outer[4])
  const slack = Math.max(1e-3, 1e-4 * Math.max(diag, 1))
  // The mesh samples the B-rep, so it can never leave the control hull and
  // must reach every vertex; curved edges and trimmed faces may legitimately
  // extend past the vertices (a tilted section circle has no vertex at its
  // extreme), so the vertex box is only a lower bound.
  for (let axis = 0; axis < 3; axis++) {
    const lo = 2 * axis,
      hi = 2 * axis + 1
    if (
      meshAabb[lo]! < outer[lo]! - slack ||
      meshAabb[hi]! > outer[hi]! + slack ||
      meshAabb[lo]! > inner[lo]! + slack ||
      meshAabb[hi]! < inner[hi]! - slack
    ) {
      throw new Error('Displayed body B-rep and mesh AABBs disagree; refuse stale mesh pairing.')
    }
  }
}
