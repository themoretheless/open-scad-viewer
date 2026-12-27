/**
 * Named parts of exact geometry in the viewport: its edges and control points
 * can be shown and chosen, and a chosen part is found again after the model
 * is rebuilt. The parts are read on demand and kept beside their snapshots.
 */
import type { MeshData } from '../core/mesh'
import { hasNativeParts, netOfPoint } from '../core/nativeTopology'
import { dot3, type Mat4, type Ray3, type Vec3 } from '../kernel/geometry/math3d'
import { clientRayInKernel, projectPointInKernel } from '../kernel/geometry/viewport'
import { hasNativeFaces, remapNativeFaceSelection } from './nativeFaceSelection'
import { followHit, samePartHit } from './nativeParts/follow'
import { PART_COLOURS, PartsLayer, type PartMark } from './nativeParts/layer'
import {
  controlPointsNear,
  edgesNear,
  partMeshes,
  type PartBody,
  type PartScene,
  type ShownNet,
} from './nativeParts/picking'
import { PointerView } from './nativeParts/pointerView'
import { TopologyStore, type TopologyLoader } from './nativeParts/topologyStore'
import type { NativePartsEvent, PickHit, SelectionMode } from './rendererContracts'
import type { DepthCandidate } from './selectionCycling'
import type { GMesh } from './types'

/** Picking radii in CSS pixels. */
const RADIUS = { edge: 8, 'control-point': 12 } as const
/** With more control points in the scene only the nets of the faces in question are shown. */
const SHOWN_POINTS = 3000
/** Distance of a display mesh from the exact surface, as part of the size of the body. */
const MESH_DEVIATION = 0.005

export interface NativePartsView {
  readonly dev: GPUDevice | null
  readonly mode: SelectionMode
  readonly meshes: readonly GMesh[]
  readonly isMeshVisible: (index: number) => boolean
  readonly selectedHit: PickHit | null
  readonly hoveredHit: PickHit | null
}

export interface PartsPointer {
  readonly viewProjection: Mat4
  /** The canvas on the page: left, top, width, height. */
  readonly rect: [number, number, number, number]
  readonly client: [number, number]
  readonly section: { readonly normal: Vec3; readonly offset: number } | null
  /** The first surface on a ray. */
  readonly cast: (ray: Ray3) => DepthCandidate<PickHit> | undefined
}

export interface NativePartsHost {
  readonly load: TopologyLoader
  /** Parts arrived: the lines on the screen may change. */
  readonly changed: () => void
  /** What a part of an earlier revision became; several hits when it was split, none when it is gone. */
  readonly found: (mesh: GMesh, hits: readonly PickHit[]) => void
  readonly report: (event: NativePartsEvent) => void
}

/** A chosen part of an earlier revision that is looked for in a new one. */
interface Search {
  readonly previous: MeshData
  readonly hit: PickHit
  readonly mesh: GMesh
}

export class NativeParts {
  private readonly store: TopologyStore
  private readonly layer = new PartsLayer()
  /** The scene, and the scene and the nets of the lines on the screen. */
  private scene: readonly GMesh[] = []
  private drawn: readonly GMesh[] = []
  private shown: readonly ShownNet[] = []
  /** The net under the pointer stays until another face is reached. */
  private focus: ShownNet | null = null
  private search: Search | null = null
  /** Parts of which one has to be chosen after a rebuild. */
  offered: readonly PickHit[] = []

  constructor(private readonly host: NativePartsHost) {
    this.store = new TopologyStore(host.load, host.changed, (_, error) =>
      host.report({ type: 'unreadable', message: error instanceof Error ? error.message : String(error) }),
    )
  }

  /** Shows what the mode, the selection and the pointer ask for. */
  update(view: NativePartsView) {
    const scene = this.partScene(view)
    const marks: PartMark[] = this.offered.map(hit => ({ hit, colour: PART_COLOURS.offered }))
    if (view.selectedHit) marks.push({ hit: view.selectedHit, colour: PART_COLOURS.selected })
    if (view.hoveredHit) marks.push({ hit: view.hoveredHit, colour: PART_COLOURS.hovered })
    this.layer.showMarks(view.dev, scene, view.mode === 'object' ? [] : marks)

    // Entering a mode of parts asks for the parts of the whole scene, before the pointer needs them.
    const bodies = view.mode === 'edge' || view.mode === 'control-point' ? [...partMeshes(scene)] : []
    const shown = view.mode === 'control-point' ? this.chooseNets(scene, view, bodies) : []
    const same = view.meshes === this.drawn && sameNets(shown, this.shown)
    this.drawn = view.meshes
    if (same) return
    this.shown = shown
    if (this.layer.showNets(view.dev, scene, shown)) return
    this.shown = []
    this.host.report({ type: 'net-too-large' })
  }

  /** Edges or control points near the pointer, the best one first. */
  near(view: NativePartsView, pointer: PartsPointer, maximum: number): DepthCandidate<PickHit>[] {
    if (view.mode !== 'edge' && view.mode !== 'control-point') return []
    const { viewProjection, rect, client, section } = pointer
    const place = PointerView.at(viewProjection, rect, client, RADIUS[view.mode], section)
    if (!place) return []
    const scene = this.partScene(view)
    return view.mode === 'edge'
      ? edgesNear(scene, place, (point, mesh) => isHidden(point, view.meshes[mesh]!, pointer), maximum)
      : controlPointsNear(scene, place, this.shown, maximum)
  }

  /** A new scene: keeps looking for a part whose body was replaced once more. */
  publish(meshes: readonly GMesh[]) {
    this.scene = meshes
    this.offered = []
    this.focus = null
    this.store.retain(meshes.flatMap(mesh => mesh.nativeGeometry ?? []))
    const { search } = this
    this.search = null
    const mesh = search?.mesh.entityId && meshes.find(({ entityId }) => entityId === search.mesh.entityId)
    if (search && mesh) this.follow(search.previous, search.hit, mesh)
  }

  /** The chosen part on a mesh of the same geometry; a changed geometry has to be searched with `follow`. */
  same(previous: MeshData, hit: PickHit, mesh: GMesh, index: number): PickHit | null {
    return hit.native
      ? samePartHit(previous, mesh, index, hit, mesh.nativeGeometry ? this.store.get(mesh.nativeGeometry) : null)
      : remapNativeFaceSelection(previous, mesh, hit, index)
  }

  /** Looks for a part of an earlier revision in the new one by its history. */
  follow(previous: MeshData, hit: PickHit, mesh: GMesh) {
    const [from, to] = [previous.nativeGeometry, mesh.nativeGeometry]
    if (!from || !to || !hasNativeParts(from) || !hasNativeParts(to)) return
    if (!hit.native && !(hasNativeFaces(previous) && hasNativeFaces(mesh))) return
    const search = (this.search = { previous, hit, mesh })
    void Promise.all([this.store.read(from), this.store.read(to)]).then(([before, after]) => {
      if (this.search !== search) return
      this.search = null
      const index = this.scene.indexOf(mesh)
      if (before && after && index >= 0) this.host.found(mesh, followHit(before, after, mesh, index, hit))
    })
  }

  draw(pass: GPURenderPassEncoder, sceneBG: GPUBindGroup, pipeline: (shader: string) => GPURenderPipeline) {
    this.layer.draw(pass, sceneBG, pipeline)
  }

  /** Forgets the scene and drops what belongs to the GPU device. */
  dispose() {
    this.layer.release()
    this.scene = this.drawn = []
    this.shown = this.offered = []
    this.search = this.focus = null
    this.store.dispose()
  }

  private partScene({ meshes, isMeshVisible }: NativePartsView): PartScene {
    return {
      meshes,
      isMeshVisible,
      topology: ({ nativeGeometry }) =>
        nativeGeometry && hasNativeParts(nativeGeometry) ? this.store.get(nativeGeometry) : null,
    }
  }

  private chooseNets(scene: PartScene, view: NativePartsView, bodies: readonly PartBody[]): ShownNet[] {
    const points = bodies.reduce((sum, [, , { nets }]) => sum + nets.weights.length, 0)
    if (points <= SHOWN_POINTS)
      return bodies.flatMap(([, mesh, { nets }]) => nets.owners.map((_, net) => ({ mesh, net })))
    if (view.hoveredHit) this.focus = netOf(scene, view.hoveredHit) ?? this.focus
    const chosen = view.selectedHit && netOf(scene, view.selectedHit)
    const nets = [chosen, this.focus].filter(net => net !== null)
    return nets.filter((net, index) => !nets.slice(0, index).some(other => sameNets([net], [other])))
  }
}

const sameNets = (a: readonly ShownNet[], b: readonly ShownNet[]) =>
  a.length === b.length && a.every(({ mesh, net }, index) => mesh === b[index]!.mesh && net === b[index]!.net)

/** The net of a face or of a control point. */
function netOf(scene: PartScene, hit: PickHit): ShownNet | null {
  const mesh = scene.meshes[hit.meshIndex]
  const nets = mesh && scene.isMeshVisible(hit.meshIndex) ? scene.topology(mesh)?.nets : null
  if (!nets?.owners.length) return null
  if (hit.native?.kind === 'control-point') return { mesh: hit.meshIndex, net: netOfPoint(nets, hit.native.index) }
  if (hit.faceId === null) return null
  // A cage has one net for all its faces.
  const net = nets.faces[0] === -1 ? 0 : nets.faces.indexOf(hit.faceId)
  return net < 0 ? null : { mesh: hit.meshIndex, net }
}

/** Whether a surface lies between the eye and a point on an edge. */
function isHidden(point: Vec3, mesh: GMesh, { viewProjection, rect, cast }: PartsPointer): boolean {
  const place = projectPointInKernel(viewProjection, point, [rect[2], rect[3]])
  if (!place) return true
  const [x, y] = [rect[0] + place[0], rect[1] + place[1]]
  const ray = clientRayInKernel(viewProjection, rect, [x, y])
  const beside = clientRayInKernel(viewProjection, rect, [x + 1, y])
  const front = ray && cast(ray)
  if (!ray || !beside || !front) return false
  const depth = dot3(
    point.map((value, axis) => value - ray.origin[axis]!),
    ray.direction,
  )
  const at = ({ origin, direction }: Ray3) => origin.map((value, axis) => value + direction[axis]! * depth)
  const [here, there] = [at(ray), at(beside)]
  const pixel = Math.hypot(...here.map((value, axis) => value - there[axis]!))
  // The triangles beside the edge are not exactly at its depth, the less so the flatter they are seen.
  const facing = Math.max(0.1, Math.abs(dot3(front.value.normal, ray.direction)))
  return front.distance < depth - (2 * pixel + MESH_DEVIATION * mesh.worldBounds.radius) / facing
}
