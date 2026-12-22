import type { Vec3 } from '../../kernel/geometry/math3d'

interface Mesh {
  readonly positions: ArrayLike<number>
  readonly indices: ArrayLike<number>
}
export interface FaceOutline {
  /** Boundary segments, directed along the winding of the face. */
  readonly segments: readonly (readonly [Vec3, Vec3])[]
}

/**
 * Boundary of one topological face: the sides its triangles do not share with each other.
 * Corners are matched by position because display meshes may repeat a vertex.
 */
export function faceOutline(mesh: Mesh, triangles: readonly number[]): FaceOutline {
  const ids = new Map<string, number>(),
    points: Vec3[] = []
  const corner = (vertex: number) => {
    const point: Vec3 = [mesh.positions[vertex * 3]!, mesh.positions[vertex * 3 + 1]!, mesh.positions[vertex * 3 + 2]!]
    const key = point.join(',')
    let id = ids.get(key)
    if (id === undefined) {
      id = points.push(point) - 1
      ids.set(key, id)
    }
    return id
  }
  const sides = new Map<string, readonly [number, number] | null>()
  for (const triangle of triangles) {
    const [a, b, c] = [0, 1, 2].map(k => corner(mesh.indices[triangle * 3 + k]!)) as [number, number, number]
    for (const [from, to] of [
      [a, b],
      [b, c],
      [c, a],
    ] as const) {
      const key = from < to ? `${from}:${to}` : `${to}:${from}`
      sides.set(key, sides.has(key) ? null : [from, to])
    }
  }
  return {
    segments: [...sides.values()].flatMap(side => (side ? [[points[side[0]]!, points[side[1]]!] as const] : [])),
  }
}

/** Screen path of an outline, and whether the face looks away from the viewer. */
export function projectFaceOutline(outline: FaceOutline, project: (point: Vec3) => readonly number[]) {
  let area = 0
  const path = outline.segments
    .map(([a, b]) => {
      const [p, q] = [project(a), project(b)]
      area += p[0]! * q[1]! - p[1]! * q[0]!
      return `M ${p[0]},${p[1]} L ${q[0]},${q[1]}`
    })
    .join(' ')
  // Screen y points down, so a face turned to the viewer winds with a negative area.
  return { path, away: area >= 0 }
}
