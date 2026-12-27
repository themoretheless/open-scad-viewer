import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { MeshData } from '../src/core/mesh'
import type { NativeGeometryArtifact } from '../src/core/nativeGeometry'
import { TopologyLineage } from '../src/core/topologyLineage'
import { transformPoint, type Mat4, type Vec3 } from '../src/kernel/geometry/math3d'
import { readNativeTopology } from '../src/kernel/nativeTopologyReader'
import { buildTextNurbsScene } from '../src/language/rushFrontendScene'
import type { NativePartsEvent, PickHit } from '../src/render/rendererContracts'
import { WebGPURenderer } from '../src/render/webgpuRenderer'

const [WIDTH, HEIGHT] = [800, 600]

/** A block from the origin to the corner. */
const block = async (...max: Vec3) =>
  (
    await buildTextNurbsScene(
      {
        language: 'rush/nurbs-1',
        units: 'mm',
        parameters: [],
        nodes: [{ id: 'block', op: 'brep_box', min: [0, 0, 0], max }],
        root: 'block',
      },
      'preview',
    )
  ).meshes

/** A renderer without a screen that reads the parts of its scene directly. */
function harness() {
  const renderer = new WebGPURenderer()
  const internal = renderer as unknown as {
    display: { topology: (source: NativeGeometryArtifact) => unknown }
    cameraState(): { viewProjection: Mat4 }
    pickAt(x: number, y: number): void
    updateHoverAt(x: number, y: number): void
    parts: { offered: readonly PickHit[] }
    hoveredHit: PickHit | null
  }
  const buffer = (size: number) => ({ size, destroy() {} })
  Object.assign(internal, {
    dev: {
      limits: { maxBufferSize: 1 << 28 },
      queue: { writeBuffer() {} },
      createBuffer: ({ size }: { size: number }) => buffer(size),
      createBindGroup: () => ({}),
    },
    canvas: {
      width: WIDTH,
      height: HEIGHT,
      clientWidth: WIDTH,
      clientHeight: HEIGHT,
      getBoundingClientRect: () => ({ left: 0, top: 0, width: WIDTH, height: HEIGHT }),
    },
    initialized: true,
    dead: false,
    lost: false,
    scheduleEdgeBufferWarmup: vi.fn(),
    requestRender: vi.fn(),
  })
  ;(internal as unknown as { pipelines: { objBGL: unknown } }).pipelines.objBGL = {}
  const topology = vi.fn(async (source: NativeGeometryArtifact) => readNativeTopology(source))
  internal.display.topology = topology
  const events: NativePartsEvent[] = []
  renderer.onNativeParts = event => events.push(event)
  /** The pixel where a point of the scene is seen. */
  const pixel = (point: Vec3): [number, number] => {
    const [x, y] = transformPoint(internal.cameraState().viewProjection, point)
    return [((x + 1) / 2) * WIDTH, ((1 - y) / 2) * HEIGHT]
  }
  return { renderer, internal, topology, events, pixel }
}

const settled = () => new Promise(resolve => setTimeout(resolve, 0))

describe('edges and control points in the viewport', () => {
  beforeEach(() => {
    vi.stubGlobal('GPUBufferUsage', { VERTEX: 1, INDEX: 2, UNIFORM: 4, COPY_DST: 8 })
  })
  afterEach(() => vi.unstubAllGlobals())

  async function scene(meshes: MeshData[], mode: 'edge' | 'control-point' | 'face') {
    const test = harness()
    test.renderer.setMeshes(meshes)
    test.renderer.setSelectionMode(mode)
    await settled()
    return test
  }

  it('chooses the edge under the pointer, not the face behind it', async () => {
    const { renderer, internal, topology, pixel } = await scene(await block(20, 30, 10), 'edge')
    expect(topology).toHaveBeenCalledOnce()
    // The upper edge at the greatest x, close to its middle; the view comes from the front right.
    const edge: Vec3 = [20, 12, 10]
    internal.pickAt(...pixel(edge))
    const hit = renderer.currentHit!
    expect(hit.native).toMatchObject({ kind: 'edge', length: 30 })
    hit.point.forEach((value, axis) => expect(value).toBeCloseTo(edge[axis]!, 3))
    internal.updateHoverAt(...pixel([20, 25, 10]))
    expect(internal.hoveredHit?.native).toMatchObject({ kind: 'edge', index: (hit.native as { index: number }).index })
    // The middle of a face has no edge, and a click there takes the choice back.
    internal.pickAt(...pixel([10, 15, 10]))
    expect([renderer.selectedIndex, renderer.currentHit]).toEqual([null, null])
  })

  it('does not find an edge behind the body', async () => {
    const { renderer, internal, pixel } = await scene(await block(20, 30, 10), 'edge')
    const far = internal.cameraState().viewProjection
    // Of the four upright edges the one that is farthest from the eye is hidden.
    const depth = (point: Vec3) => transformPoint(far, point)[2]
    const upright: Vec3[] = [
      [0, 0, 3],
      [20, 0, 3],
      [20, 30, 3],
      [0, 30, 3],
    ]
    const hidden = upright.reduce((a, b) => (depth(a) > depth(b) ? a : b))
    internal.pickAt(...pixel(hidden))
    expect(renderer.currentHit).toBeNull()
  })

  it('keeps an edge through a rebuild that makes it longer', async () => {
    const [before, after] = [await block(20, 30, 10), await block(20, 45, 10)]
    const { renderer, internal, events, pixel } = await scene(before, 'edge')
    internal.pickAt(...pixel([20, 12, 10]))
    const hit = renderer.currentHit!
    renderer.setMeshes(after)
    expect(renderer.restoreNativeSelection(before[0]!, hit, 0)).toBe(false)
    renderer.selectMesh(0)
    await vi.waitFor(() => expect(renderer.currentHit?.native).toMatchObject({ kind: 'edge', length: 45 }))
    expect(renderer.currentHit!.native!.reference).not.toEqual(hit.native!.reference)
    expect(events).toEqual([])
    // The same geometry again needs no search.
    const again = await block(20, 45, 10)
    const chosen = renderer.currentHit!
    renderer.setMeshes(again)
    renderer.selectMesh(null)
    expect(renderer.restoreNativeSelection(after[0]!, chosen, 0)).toBe(true)
    expect(renderer.currentHit!.native).toEqual(chosen.native)
  })

  it('leaves a new choice of the user alone', async () => {
    const [before, after] = [await block(20, 30, 10), await block(20, 45, 10)]
    const { renderer, internal, pixel } = await scene(before, 'edge')
    internal.pickAt(...pixel([20, 12, 10]))
    const hit = renderer.currentHit!
    renderer.setMeshes(after)
    renderer.restoreNativeSelection(before[0]!, hit, 0)
    renderer.selectMesh(null)
    await settled()
    await settled()
    expect([renderer.selectedIndex, renderer.currentHit]).toEqual([null, null])
  })

  it('chooses control points and falls back to the face around them', async () => {
    const { renderer, internal, pixel } = await scene(await block(20, 30, 10), 'control-point')
    internal.pickAt(...pixel([20, 0, 10]))
    expect(renderer.currentHit!.point).toEqual([20, 0, 10])
    expect(renderer.currentHit!.native).toMatchObject({ kind: 'control-point', weight: 1 })
    // Faces that meet there have a control point each; more clicks go through them.
    expect(renderer.currentHit!.cycleCount).toBe(3)
    internal.pickAt(...pixel([10, 15, 10]))
    expect(renderer.currentHit).toMatchObject({ faceId: expect.any(Number) })
    expect(renderer.currentHit!.native).toBeUndefined()
  })

  it('measures from an edge in its mode, and from a surface where no edge is near', async () => {
    const { renderer, internal, pixel } = await scene(await block(20, 30, 10), 'edge')
    renderer.setMeasureMode(true)
    internal.pickAt(...pixel([20, 12, 10]))
    internal.pickAt(...pixel([10, 15, 10]))
    const measured = vi.fn()
    renderer.onMeasurementChange = measured
    internal.pickAt(...pixel([20, 12, 10]))
    expect(measured).toHaveBeenCalled()
    expect(renderer.currentHit?.native?.kind).toBe('edge')
  })

  it('asks for a choice when a face was split and takes the answer', async () => {
    const meshes = await block(20, 30, 10)
    const { renderer, internal, events, topology, pixel } = await scene(meshes, 'face')
    internal.pickAt(...pixel([10, 15, 10]))
    const hit = renderer.currentHit!
    const face = hit.faceId!
    // The next model says that this face became two of its faces.
    const next = await block(20, 45, 10)
    const from = readNativeTopology(meshes[0]!.nativeGeometry!)!
    const to = readNativeTopology(next[0]!.nativeGeometry!)!
    const parts = [face, (face + 1) % 6].map(index => to.faces[index]!)
    const names = new TopologyLineage()
    names.introduce(from.faces[face]!, 'face')
    names.split(from.faces[face]!, parts)
    const lineage = names.snapshot()
    topology.mockImplementation(async native => (native.revision === from.revision ? from : { ...to, lineage }))
    renderer.setMeshes(next)
    renderer.restoreNativeSelection(meshes[0]!, hit, 0)
    renderer.selectMesh(0)
    await vi.waitFor(() => expect(events).toHaveLength(1))
    expect(events).toEqual([{ type: 'choice', part: 'face', count: 2 }])
    expect(internal.parts.offered.map(({ faceId }) => faceId)).toEqual([face, (face + 1) % 6])
    expect(renderer.currentHit).toBeNull()
    internal.pickAt(...pixel([10, 15, 10]))
    expect(renderer.currentHit?.faceId).toBe(face)
    expect(internal.parts.offered).toEqual([])
  })
})
