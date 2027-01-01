import type { MeshData, MeshMaterial } from '../../core/mesh'
import type { PhotoReconstruction, PhotoSurface } from './kernel'
import { fillVertexNormalsInKernel } from '../../kernel/geometry/meshAnalysis'
import { buildMeshBvh } from '../../kernel/meshBvh'
import { extractSemanticEdges } from '../../kernel/meshTopology'
import { rayPoint, rayTriangle, type PhotoRay } from './picking'
import type { PhotoPoint } from './size'

type RecoveredCamera = PhotoReconstruction['cameras'][number]
type Vector3 = [number, number, number]
export type PhotoPreviewMode = 'points' | 'surface' | 'solid'
const MAX_PREVIEW_POINTS = 6000
const SEEN_COLOR: MeshData['color'] = [0.7, 0.75, 0.8, 1]
/** Parts of a closed body that no photo showed. */
export const FILLED_COLOR: MeshData['color'] = [0.95, 0.5, 0.15, 1]
/** Part of its own colour that a surface keeps in the shadow, so that the two stay apart there. */
const SHADOW_SHARE = 0.3
/** How far from a point a click may be; the view is 100 units wide. */
const POINT_PICK_RADIUS = 1
const MARKER_FACES = [0, 2, 1, 0, 1, 3, 1, 2, 3, 2, 0, 3]
const IDENTITY = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]

interface PreviewCoordinates {
  positions: Float32Array
  center: Vector3
  scale: number
  depth: number
  /** From the reconstruction to the view. */
  place: (point: PhotoPoint) => Vector3
}

/** All view adapters use the same transform; export coordinates never pass through it. */
function previewCoordinates(surface: PhotoSurface, camera?: RecoveredCamera): PreviewCoordinates {
  const count = surface.positions.length / 3
  const low: Vector3 = [Infinity, Infinity, Infinity]
  const high: Vector3 = [-Infinity, -Infinity, -Infinity]
  const depths: number[] = []
  const transformed = new Float64Array(surface.positions.length)
  const turn = (x: number, y: number, z: number): Vector3 => {
    if (!camera) return [x, y, z]
    const r = camera.rotation,
      t = camera.translation
    const q0 = t[0]! + r[0]![0]! * x + r[0]![1]! * y + r[0]![2]! * z
    const q1 = t[1]! + r[1]![0]! * x + r[1]![1]! * y + r[1]![2]! * z
    const q2 = t[2]! + r[2]![0]! * x + r[2]![1]! * y + r[2]![2]! * z
    return [q0, q2, -q1]
  }
  for (let i = 0; i < count; i++) {
    const [px, py, pz] = turn(surface.positions[i * 3]!, surface.positions[i * 3 + 1]!, surface.positions[i * 3 + 2]!)
    if (camera && py > 0) depths.push(py)
    low[0] = Math.min(low[0], px)
    low[1] = Math.min(low[1], py)
    low[2] = Math.min(low[2], pz)
    high[0] = Math.max(high[0], px)
    high[1] = Math.max(high[1], py)
    high[2] = Math.max(high[2], pz)
    transformed[i * 3] = px
    transformed[i * 3 + 1] = py
    transformed[i * 3 + 2] = pz
  }
  const center: Vector3 = count ? (low.map((value, axis) => (value + high[axis]!) / 2) as Vector3) : [0, 0, 0]
  const extent = count ? Math.max(...high.map((value, axis) => value - low[axis]!)) : 0
  const scale = extent > 0 ? 100 / extent : 1
  const positions = new Float32Array(transformed.length)
  for (let i = 0; i < transformed.length; i++) positions[i] = (transformed[i]! - center[i % 3]!) * scale
  depths.sort((a, b) => a - b)
  const place = (point: PhotoPoint) =>
    turn(...(point as Vector3)).map((value, axis) => (value - center[axis]!) * scale) as Vector3
  return { positions, center, scale, depth: depths[Math.floor(depths.length / 2)] ?? 1, place }
}

function renderMesh(
  vertices: Float32Array,
  indices: Uint32Array,
  color: MeshData['color'],
  surface: boolean,
): MeshData {
  fillVertexNormalsInKernel(vertices, indices)
  return shadedMesh(vertices, indices, color, surface)
}

function litMaterial([red, green, blue]: MeshData['color']): MeshMaterial {
  const light = 1 - SHADOW_SHARE
  return {
    id: 'photo',
    name: 'Photo surface',
    baseColor: [light, light, light],
    metallic: 1,
    roughness: 1,
    emissive: [red * SHADOW_SHARE, green * SHADOW_SHARE, blue * SHADOW_SHARE],
    shadingModel: 'phong',
  }
}

/** Same for vertices that have their normals already. */
function shadedMesh(
  vertices: Float32Array,
  indices: Uint32Array,
  color: MeshData['color'],
  surface: boolean,
  lit = surface,
): MeshData {
  const edges = surface
    ? extractSemanticEdges(vertices, indices)
    : {
        indices: new Uint32Array(),
        diagnostics: { boundary: 0, crease: 0, nonManifold: 0, degenerate: 0 },
      }
  return {
    vertices,
    indices,
    color,
    ...(lit ? { material: litMaterial(color) } : {}),
    bvh: buildMeshBvh(vertices, indices),
    edgeIndices: edges.indices,
    topology: edges.diagnostics,
    faceIds: Uint32Array.from({ length: indices.length / 3 }, (_, i) => i),
    provenance: [],
    transform: new Float32Array(IDENTITY),
  }
}

function markerMesh(points: Float32Array, markers: readonly number[], color: MeshData['color']): MeshData {
  const vertices = new Float32Array(markers.length * 24)
  const indices = new Uint32Array(markers.length * 12)
  // Normalized preview spans 100 units. A small lower bound also handles a single point.
  const size = 0.4
  markers.forEach((point, i) => {
    const x = points[point * 3]!,
      y = points[point * 3 + 1]!,
      z = points[point * 3 + 2]!
    const start = i * 24
    vertices.set([x + size, y, z], start)
    vertices.set([x - size, y, z], start + 6)
    vertices.set([x, y + size, z], start + 12)
    vertices.set([x, y, z + size], start + 18)
    for (let face = 0; face < MARKER_FACES.length; face++) indices[i * 12 + face] = i * 4 + MARKER_FACES[face]!
  })
  return renderMesh(vertices, indices, color, false)
}

/** Result-scoped cache: mode switches reuse transformed points and already built BVHs. */
export class PhotoPreview {
  private readonly coordinates: PreviewCoordinates
  private readonly cachedMeshes = new Map<PhotoPreviewMode, MeshData[]>()

  constructor(
    private readonly surface: PhotoSurface & { filled?: Uint8Array },
    private readonly sourceCamera?: RecoveredCamera,
  ) {
    this.coordinates = previewCoordinates(surface, sourceCamera)
  }

  meshes(mode: PhotoPreviewMode): MeshData[] {
    const cached = this.cachedMeshes.get(mode)
    if (cached) return cached
    const meshes = mode === 'points' ? this.cloudMeshes() : mode === 'solid' ? this.solidMeshes() : [this.surfaceMesh()]
    this.cachedMeshes.set(mode, meshes)
    return meshes
  }

  /** Where a point of the reconstruction is in the view. */
  toView(point: PhotoPoint): Vector3 {
    return this.coordinates.place(point)
  }

  /** The shown point under a ray of the view, in coordinates of the reconstruction. */
  pick(mode: PhotoPreviewMode, ray: PhotoRay): PhotoPoint | null {
    const { positions } = this.coordinates
    const { positions: source, triangles } = this.surface
    const at = (point: number) => [0, 1, 2].map(axis => source[point * 3 + axis]!)
    if (mode === 'points' || !triangles.length) {
      const point = rayPoint(ray, positions, POINT_PICK_RADIUS, this.pointStep())
      return point === null ? null : (at(point) as unknown as PhotoPoint)
    }
    const hit = rayTriangle(ray, positions, triangles)
    if (!hit) return null
    const corners = [0, 1, 2].map(corner => at(triangles[hit.triangle * 3 + corner]!))
    return [0, 1, 2].map(axis =>
      corners.reduce((sum, corner, k) => sum + corner[axis]! * hit.weights[k]!, 0),
    ) as unknown as PhotoPoint
  }

  private pointStep(): number {
    return Math.max(1, Math.ceil(this.surface.positions.length / 3 / MAX_PREVIEW_POINTS))
  }

  frame(aspect: number) {
    if (!this.sourceCamera) return null
    const { center, scale, depth } = this.coordinates
    const camera = this.sourceCamera
    const safeAspect = Number.isFinite(aspect) && aspect > 0 ? aspect : 1
    return {
      fovY: 2 * Math.atan(Math.max(camera.cy, camera.cx / Math.max(safeAspect, 0.1)) / camera.focal) * 1.05,
      camera: {
        yaw: 0,
        pitch: 0,
        distance: depth * scale,
        target: [-center[0] * scale, (depth - center[1]) * scale, -center[2] * scale] as Vector3,
        projection: 'perspective' as const,
      },
    }
  }

  private surfaceMesh(): MeshData {
    const { positions } = this.coordinates
    const count = positions.length / 3
    if (!this.surface.triangles.length) {
      const step = this.pointStep()
      const markers: number[] = []
      for (let i = 0; i < count; i += step) markers.push(i)
      return markerMesh(positions, markers, SEEN_COLOR)
    }
    return renderMesh(this.vertices(), Uint32Array.from(this.surface.triangles), SEEN_COLOR, true)
  }

  private vertices(): Float32Array {
    const { positions } = this.coordinates
    const vertices = new Float32Array(positions.length * 2)
    for (let i = 0; i < positions.length; i++) vertices[Math.floor(i / 3) * 6 + (i % 3)] = positions[i]!
    return vertices
  }

  /** Seen and filled parts as two meshes; normals of the whole keep the border between them smooth. */
  private solidMeshes(): MeshData[] {
    const { triangles, filled } = this.surface
    const vertices = this.vertices()
    fillVertexNormalsInKernel(vertices, Uint32Array.from(triangles))
    const parts: [number[], number[]] = [[], []]
    for (let i = 0; i < triangles.length; i += 3) {
      const corners = [triangles[i]!, triangles[i + 1]!, triangles[i + 2]!]
      parts[corners.some(corner => filled?.[corner]) ? 1 : 0].push(...corners)
    }
    return parts.flatMap((part, k) =>
      part.length ? [shadedMesh(vertices, Uint32Array.from(part), k ? FILLED_COLOR : SEEN_COLOR, false, true)] : [],
    )
  }

  /** Builds only the displayed batches, avoiding a discarded full-cloud BVH/topology pass. */
  private cloudMeshes(): MeshData[] {
    const { positions } = this.coordinates
    const colors = this.surface.colors
    const count = positions.length / 3
    const step = this.pointStep()
    const groups = new Map<number, { markers: number[]; color: Vector3 }>()
    for (let source = 0; source < count; source += step) {
      const colored = source * 3 + 2 < colors.length
      const red = colored ? colors[source * 3]! : 180
      const green = colored ? colors[source * 3 + 1]! : 180
      const blue = colored ? colors[source * 3 + 2]! : 180
      const key = Math.floor(red / 64) * 16 + Math.floor(green / 64) * 4 + Math.floor(blue / 64)
      let group = groups.get(key)
      if (!group) {
        group = { markers: [], color: [0, 0, 0] }
        groups.set(key, group)
      }
      group.markers.push(source)
      group.color[0]! += red
      group.color[1]! += green
      group.color[2]! += blue
    }
    return [...groups.values()].map(group =>
      markerMesh(positions, group.markers, [
        group.color[0]! / group.markers.length / 255,
        group.color[1]! / group.markers.length / 255,
        group.color[2]! / group.markers.length / 255,
        1,
      ]),
    )
  }
}

export function photoMesh(surface: PhotoSurface, camera?: RecoveredCamera): MeshData {
  return new PhotoPreview(surface, camera).meshes('surface')[0]!
}
export function photoCloudMeshes(surface: PhotoSurface, camera?: RecoveredCamera): MeshData[] {
  return new PhotoPreview(surface, camera).meshes('points')
}
export function photoCameraFrame(surface: PhotoSurface, camera: RecoveredCamera, aspect: number) {
  return new PhotoPreview(surface, camera).frame(aspect)!
}
