import { beforeAll, beforeEach, afterEach, expect, it, vi } from 'vitest'
import type { MeshData, MeshLodLevel } from '../src/core/mesh'
import { buildMeshBvh } from '../src/kernel/meshBvh'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { DISPLAY_BUDGET_PRESETS } from '../src/render/displayScheduler'
import { MeshDisplayController } from '../src/render/meshDisplayController'
import { RecordingLevels } from '../src/render/recordingLevels'
import { RecordingRenderer } from '../src/render/recordingRenderer'
import type { ViewerLodCamera } from '../src/render/viewerLod'

/** Unit sphere of `n` meridians: 2n(n − 1) triangles, off the true sphere by about 5/n². */
function sphere(n: number): MeshLodLevel {
  const vertices: number[] = []
  for (let i = 0; i <= n; i++)
    for (let j = 0; j <= n; j++) {
      const a = (Math.PI * i) / n
      const b = (2 * Math.PI * j) / n
      const p = [Math.sin(a) * Math.cos(b), Math.sin(a) * Math.sin(b), Math.cos(a)]
      vertices.push(...p, ...p)
    }
  const at = (i: number, j: number) => i * (n + 1) + j
  const indices: number[] = []
  for (let i = 0; i < n; i++)
    for (let j = 0; j < n; j++) {
      if (i) indices.push(at(i, j), at(i + 1, j), at(i, j + 1))
      if (i < n - 1) indices.push(at(i, j + 1), at(i + 1, j), at(i + 1, j + 1))
    }
  const points = new Float32Array(vertices)
  const triangles = new Uint32Array(indices)
  return {
    vertices: points,
    indices: triangles,
    edgeIndices: new Uint32Array(0),
    faceIds: new Uint32Array(triangles.length / 3),
    provenance: [],
    bvh: buildMeshBvh(points, triangles),
    triangleCount: triangles.length / 3,
    errorUpper: 5 / (n * n),
  }
}
const lods = [sphere(8), sphere(32), sphere(96)]
const counts = lods.map(level => level.triangleCount)
const ball = (z: number, id = `ball${z}`): MeshData =>
  ({
    ...lods[2],
    lods,
    entityId: id,
    geometryAssetId: 'asset:ball',
    color: [1, 0, 0, 1],
    transform: new Float32Array([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, z, 0, 0, 0, 1]),
  }) as unknown as MeshData
const camera: ViewerLodCamera = {
  eye: [0, 0, 0],
  distance: 10,
  eyeDistance: 10,
  fovY: Math.PI / 4,
  projection: 'perspective',
  viewportHeightPx: 1000,
}
const all = () => true
/** Draws frames until the levels asked for on idle callbacks have landed. */
async function settle(levels: RecordingLevels, view = camera, visible: (index: number) => boolean = all) {
  for (let i = 0; i < 8; i++) {
    levels.frame(view, visible)
    await new Promise(resolve => setTimeout(resolve, 0))
  }
  return levels.state
}

beforeAll(async () => {
  await warmGeometryKernel()
})
beforeEach(() => vi.stubGlobal('GPUBufferUsage', { VERTEX: 1, INDEX: 2, COPY_DST: 4, UNIFORM: 8 }))
afterEach(() => vi.unstubAllGlobals())

it('draws every mesh at the level the plan and the camera ask for', async () => {
  const levels = new RecordingLevels(() => {})
  levels.stage([ball(-4), ball(-40), ball(-400), ball(-4000)])
  const state = await settle(levels)
  expect(state.problems).toEqual([])
  expect(state.meshes.map(mesh => mesh.levels)).toEqual([counts, counts, counts, counts])
  // Closer means finer, and the farthest ball is a dot drawn as a box.
  const drawn = state.meshes.map(mesh => mesh.triangles)
  expect(drawn).toEqual([...drawn].sort((a, b) => b - a))
  expect(drawn[0]).toBe(counts[2])
  expect(drawn[1]).toBeLessThan(counts[2]!)
  expect(state.meshes[3]).toMatchObject({ planned: 'bounding-box', maxLevel: 0, boxed: true, triangles: 0 })
  expect(state.drawnTriangles).toBe(drawn.reduce((a, b) => a + b, 0))
  expect(state.publishedTriangles).toBe(4 * counts[2]!)
  expect(state.boxes).toBe(state.meshes.filter(mesh => mesh.boxed).length)
  levels.dispose()
  expect(levels.state.bufferBytes).toBe(0)
})

it('keeps the plan while the camera flies in and the quality changes', async () => {
  const levels = new RecordingLevels(() => {})
  levels.stage([ball(0)])
  const at = async (distance: number) =>
    (await settle(levels, { ...camera, eye: [0, 0, distance], distance, eyeDistance: distance })).meshes[0]!
  const path = []
  for (const distance of [3000, 300, 100, 30, 4]) {
    path.push((await at(distance)).triangles)
    expect(levels.state.problems).toEqual([])
  }
  expect(path[0]).toBe(0)
  expect(path).toEqual([...path].sort((a, b) => a - b))
  expect(path.at(-1)).toBe(counts[2])
  // So close that no level is good enough: the finest one stays.
  expect((await at(1.02)).triangles).toBe(counts[2])
  levels.setBudget({ ...DISPLAY_BUDGET_PRESETS.low, boundingBoxProxies: false })
  const far = await at(3000)
  expect(far).toMatchObject({ planned: 'bounding-box', boxed: false, bound: 0, triangles: counts[0] })
  expect(levels.state.problems).toEqual([])
  // Hidden meshes are neither planned nor drawn.
  expect(await settle(levels, camera, () => false)).toMatchObject({ meshes: [], drawnTriangles: 0, boxes: 0 })
  levels.dispose()
})

it('says where a frame parts from the plan', async () => {
  const controller = new MeshDisplayController(() => {})
  const levels = new RecordingLevels(() => {}, controller)
  levels.stage([ball(-4000)])
  await settle(levels)
  expect(levels.state.problems).toEqual([])
  // A frame that skips the display step shows the ball in full although the plan is a box.
  vi.spyOn(controller, 'update').mockImplementation(({ meshes }) => {
    const mesh = meshes[0]!
    mesh.displayBox = false
    mesh.lod!.current = 2
    return []
  })
  levels.frame(camera, all)
  const text = levels.state.problems.join('\n')
  expect(text).toContain('shows level 2, the plan stops at 0')
  expect(text).toContain('says level 2 but shows other geometry')
  expect(text).toContain('is not a box, the plan says bounding-box')
  levels.stage([{ ...ball(0), vertices: new Float32Array(5) }])
  expect(levels.state.problems[0]).toContain('scene refused: Invalid mesh buffer layout')
})

it('reports the levels of the recorded viewport', async () => {
  const frames: FrameRequestCallback[] = []
  vi.stubGlobal('requestAnimationFrame', (frame: FrameRequestCallback) => frames.push(frame))
  vi.stubGlobal('cancelAnimationFrame', () => {})
  const renderer = new RecordingRenderer()
  await renderer.init({ clientHeight: 600, clientWidth: 800 } as HTMLCanvasElement)
  renderer.setMeshes([ball(0, 'a'), ball(3, 'b')])
  const draw = async () => {
    for (let i = 0; i < 8; i++) {
      frames.splice(0).forEach(frame => frame(0))
      await new Promise(resolve => setTimeout(resolve, 0))
    }
    return renderer.snapshot().levels
  }
  renderer.restoreCameraState({ ...renderer.getCameraState(), distance: 5 })
  const near = await draw()
  expect(near.problems).toEqual([])
  expect(near.meshes).toHaveLength(2)
  renderer.restoreCameraState({ ...renderer.getCameraState(), distance: 5000 })
  const far = await draw()
  expect(far).toMatchObject({ problems: [], boxes: 2, drawnTriangles: 0 })
  expect(near.drawnTriangles).toBeGreaterThan(0)
  renderer.destroy()
})
