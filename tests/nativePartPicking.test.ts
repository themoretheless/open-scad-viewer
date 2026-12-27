import { describe, expect, it, vi } from 'vitest'
import type { NativeGeometryArtifact } from '../src/core/nativeGeometry'
import type { NativeTopology } from '../src/core/nativeTopology'
import { topoIdFromText } from '../src/core/topologyLineage'
import { identity, lookAt, multiply, perspective, type Mat4, type Vec3 } from '../src/kernel/geometry/math3d'
import { NativeParts, type NativePartsHost, type NativePartsView } from '../src/render/nativeParts'
import { PointerView } from '../src/render/nativeParts/pointerView'
import type { PickHit } from '../src/render/rendererContracts'
import type { GMesh } from '../src/render/types'

const RECT: [number, number, number, number] = [100, 50, 800, 600]
/** The middle of the canvas on the page. */
const MIDDLE: [number, number] = [500, 350]

/** Looks down on the plane z = 0 from the height 10. */
const camera = (): Mat4 =>
  multiply(perspective(Math.PI / 2, 800 / 600, 0.1, 100), lookAt([0, 0, 10], [0, 0, 0], [0, 1, 0]))

const view = (client = MIDDLE, radius = 8, section: { normal: Vec3; offset: number } | null = null) =>
  PointerView.at(camera(), RECT, client, radius, section)!

describe('the pointer and thin things', () => {
  it('measures the distance to a line in picking radii', () => {
    // At the depth 10 a pixel is 20 / 600 millimetres.
    const pixel = 20 / 600
    const line = new Float64Array([-3, 4 * pixel, 0, 5, 4 * pixel, 0])
    const place = view().line(line, 0, 2)!
    expect(place.distance).toBeCloseTo(0.5, 9)
    expect(place.point[0]).toBeCloseTo(0, 9)
    expect(place.point[1]).toBeCloseTo(4 * pixel, 9)
    expect(place.depth).toBeCloseTo(10, 9)
    expect(view(MIDDLE, 3).line(line, 0, 2)).toBeNull()
  })

  it('finds the place in space on a line that runs away from the eye', () => {
    const line = new Float64Array([-4, 0, 6, 4, 0, -30])
    const place = view().line(line, 0, 2)!
    expect(place.distance).toBeCloseTo(0, 9)
    // The line crosses the view axis in its middle, which is not the middle on the screen.
    place.point.forEach((value, axis) => expect(value).toBeCloseTo([0, 0, -12][axis]!, 9))
    expect(place.depth).toBeCloseTo(22, 9)
  })

  it('ignores what is behind the eye or cut away', () => {
    expect(view().line(new Float64Array([0, 0, 11, 0, 0, 15]), 0, 2)).toBeNull()
    expect(view().point(new Float64Array([0, 0, 11]), 0)).toBeNull()
    // The visible side of the section lies above z = 1.
    const cut = view(MIDDLE, 8, { normal: [0, 0, 1], offset: 1 })
    expect(cut.point(new Float64Array([0, 0, 0]), 0)).toBeNull()
    expect(cut.point(new Float64Array([0, 0, 2]), 0)!.distance).toBeCloseTo(0, 9)
    const line = cut.line(new Float64Array([-1, 0, 0, 1, 0, 2]), 0, 2)!
    expect(line.point[2]).toBeGreaterThanOrEqual(1 - 1e-9)
  })

  it('takes a line that starts behind the eye', () => {
    const place = view().line(new Float64Array([0, 0, 20, 0, 0, -5]), 0, 2)!
    expect(place.distance).toBeCloseTo(0, 6)
  })

  it('skips balls away from the pointer and keeps those that reach it', () => {
    expect(view().reaches(0, 0, 0, 0)).toBe(true)
    expect(view().reaches(5, 0, 0, 1)).toBe(false)
    expect(view().reaches(5, 0, 0, 5)).toBe(true)
    expect(view().reaches(0, 0, 30, 1)).toBe(false)
  })

  it('looks at a moved body in its own coordinates', () => {
    const transform = identity()
    transform[3] = 2
    const place = view()
      .of(transform)
      .point(new Float64Array([-2, 0, 0]), 0)!
    expect(place.distance).toBeCloseTo(0, 9)
    expect(place.point).toEqual([-2, 0, 0])
  })
})

const revision = (letter: string) => letter.repeat(64)
const artifact = (letter: string): NativeGeometryArtifact =>
  ({
    schemaVersion: 1,
    kind: 'brep',
    nodeId: 'part',
    revision: revision(letter),
    documentRevision: revision('d'),
    geometryJson: '{}',
  }) as unknown as NativeGeometryArtifact

/** One square face of side 4 around the origin with an edge on every side. */
function square(names = ['a', 'b', 'c', 'd'], faceName = 'top'): NativeTopology {
  const corners = [
    [-2, -2, 0],
    [2, -2, 0],
    [2, 2, 0],
    [-2, 2, 0],
  ]
  const points = names.flatMap((_, index) => [...corners[index]!, ...corners[(index + 1) % 4]!])
  const owner = topoIdFromText(faceName, 'face')
  return {
    revision: revision('1'),
    faces: [owner],
    edges: {
      names: names.map(name => topoIdFromText(name, 'edge')),
      starts: new Uint32Array(names.map((_, index) => index * 2).concat(names.length * 2)),
      points: new Float64Array(points),
      balls: new Float64Array(names.flatMap((_, index) => [0, 0, 0, 3 + index * 0])),
      faces: new Int32Array(names.flatMap(() => [0, -1])),
      deviation: 0,
    },
    nets: {
      owners: [owner],
      faces: new Int32Array([0]),
      columns: new Uint32Array([2]),
      starts: new Uint32Array([0, 4]),
      points: new Float64Array([-2, -2, 0, -2, 2, 0, 2, -2, 0, 2, 2, 0]),
      weights: new Float64Array([1, 1, 1, 0.5]),
      linkStarts: new Uint32Array([0, 4]),
      links: new Uint32Array([0, 1, 2, 3, 0, 2, 1, 3]),
    },
    lineage: null,
  }
}

function mesh(nativeGeometry: NativeGeometryArtifact, more: Partial<GMesh> = {}): GMesh {
  return {
    nativeGeometry,
    entityId: 'entity:native/part',
    transform: identity(),
    provenance: [],
    faceIds: new Uint32Array([0]),
    faceIdsAuthoritative: true,
    vertices: new Float32Array([-2, -2, 0, 0, 0, 1, 2, -2, 0, 0, 0, 1, 2, 2, 0, 0, 0, 1]),
    indices: new Uint32Array([0, 1, 2]),
    worldBounds: { center: [0, 0, 0], radius: 3 },
    ...more,
  } as unknown as GMesh
}

function setup(topologies: Record<string, NativeTopology | null>) {
  const calls = { changed: vi.fn(), found: vi.fn(), report: vi.fn() }
  const load = vi.fn<NativePartsHost['load']>(async source => topologies[source.revision[0]!] ?? null)
  const parts = new NativeParts({ load, ...calls })
  const scene = (meshes: GMesh[], more: Partial<NativePartsView> = {}): NativePartsView => ({
    dev: null,
    mode: 'edge',
    meshes,
    isMeshVisible: () => true,
    selectedHit: null,
    hoveredHit: null,
    ...more,
  })
  const pointer = (
    client: [number, number],
    cast: () => ReturnType<Parameters<NativeParts['near']>[1]['cast']> = () => undefined,
  ) => ({
    viewProjection: camera(),
    rect: RECT,
    client,
    section: null,
    cast,
  })
  return { parts, load, scene, pointer, ...calls }
}

/** The pixel of a point of the plane z = 0. */
const pixel = (x: number, y: number): [number, number] => [500 + x * 30, 350 - y * 30]

describe('choosing named parts', () => {
  it('reads the parts when they are first needed and then finds the nearest edge', async () => {
    const { parts, load, scene, pointer, changed } = setup({ '1': square() })
    const meshes = [mesh(artifact('1'))]
    parts.publish(meshes)
    expect(load).not.toHaveBeenCalled()
    expect(parts.near(scene(meshes), pointer(pixel(1, -2)), 8)).toEqual([])
    await vi.waitFor(() => expect(changed).toHaveBeenCalledOnce())
    const [first, ...others] = parts.near(scene(meshes), pointer(pixel(1, -2.1)), 8)
    expect(others).toEqual([])
    expect(first!.key).toBe('e:0:0')
    expect(first!.value).toMatchObject({ meshIndex: 0, triangleIndex: -1, faceId: null })
    expect(first!.value.native).toMatchObject({ kind: 'edge', index: 0, length: 4 })
    expect(first!.value.native!.reference).toMatchObject({ nodeId: 'part', edgeId: topoIdFromText('a', 'edge') })
    first!.value.point.forEach((value, axis) => expect(value).toBeCloseTo([1, -2, 0][axis]!, 6))
    expect(load).toHaveBeenCalledOnce()
    // Nothing is near the middle of the face.
    expect(parts.near(scene(meshes), pointer(pixel(0, 0)), 8)).toEqual([])
  })

  it('offers both edges at a corner and prefers visible ones', async () => {
    const lower = identity()
    lower[11] = -3
    const { parts, scene, pointer } = setup({ '1': square() })
    const meshes = [
      mesh(artifact('1')),
      mesh(artifact('1'), { transform: lower, worldBounds: { center: [0, 0, -3], radius: 3 } as GMesh['worldBounds'] }),
    ]
    parts.publish(meshes)
    parts.near(scene(meshes), pointer(pixel(2, 2)), 8)
    await Promise.resolve()
    const corner = parts.near(scene(meshes), pointer(pixel(2, 2)), 8)
    expect(corner.map(({ key }) => key)).toEqual(['e:0:1', 'e:0:2'])
    // The lower body is hidden by the upper one; its edges alone are not found.
    const surface = (): ReturnType<Parameters<NativeParts['near']>[1]['cast']> => ({
      key: 'f',
      distance: 9.9,
      value: { normal: [0, 0, 1] } as unknown as PickHit,
    })
    const under = pixel((2 * 10) / 13, 0)
    expect(parts.near(scene(meshes), pointer(under), 8).map(({ key }) => key)).toEqual(['e:1:1'])
    expect(parts.near(scene(meshes), pointer(under, surface), 8)).toEqual([])
    // A body that is not shown has no parts to choose.
    expect(parts.near(scene(meshes, { isMeshVisible: index => index === 0 }), pointer(under), 8)).toEqual([])
  })

  it('finds control points of the shown nets', async () => {
    const { parts, scene, pointer, changed } = setup({ '1': square() })
    const meshes = [mesh(artifact('1'))]
    parts.publish(meshes)
    const view = scene(meshes, { mode: 'control-point' })
    parts.update(view)
    await vi.waitFor(() => expect(changed).toHaveBeenCalled())
    // Points appear with the nets.
    expect(parts.near(view, pointer(pixel(2, 2)), 8)).toEqual([])
    parts.update(view)
    const [point] = parts.near(view, pointer(pixel(2, 2)), 8)
    expect(point!.key).toBe('c:0:3')
    expect(point!.value.point).toEqual([2, 2, 0])
    expect(point!.value.native).toMatchObject({ kind: 'control-point', index: 3, weight: 0.5, place: [2, 2] })
  })

  it('reports a body whose parts cannot be read, once', async () => {
    const { parts, load, scene, pointer, report } = setup({})
    load.mockRejectedValue(new Error('damaged'))
    const meshes = [mesh(artifact('1'))]
    parts.publish(meshes)
    for (let pass = 0; pass < 3; pass++) {
      expect(parts.near(scene(meshes), pointer(pixel(2, 2)), 8)).toEqual([])
      await new Promise(resolve => setTimeout(resolve))
    }
    expect(report.mock.calls).toEqual([[{ type: 'unreadable', message: 'damaged' }]])
    expect(load).toHaveBeenCalledOnce()
  })
})

describe('a chosen part after a rebuild', () => {
  const edgeOf = async (test: ReturnType<typeof setup>, meshes: GMesh[], at: [number, number]) => {
    test.parts.near(test.scene(meshes), test.pointer(at), 8)
    await vi.waitFor(() => expect(test.changed).toHaveBeenCalled())
    return test.parts.near(test.scene(meshes), test.pointer(at), 8)[0]!.value
  }

  it('is the same at once on the same geometry', async () => {
    const test = setup({ '1': square() })
    const [before, after] = [mesh(artifact('1')), mesh(artifact('1'))]
    test.parts.publish([before])
    const hit = await edgeOf(test, [before], pixel(1, -2))
    test.parts.publish([after])
    const same = test.parts.same(before, hit, after, 0)!
    expect(same.native).toEqual(hit.native)
    // A moved body is not the same part of the scene.
    const moved = identity()
    moved[3] = 1
    expect(test.parts.same(before, hit, mesh(artifact('1'), { transform: moved }), 0)).toBeNull()
  })

  it('is searched by its name in changed geometry', async () => {
    const test = setup({ '1': square(), '2': square(['x', 'y', 'a', 'z']) })
    const [before, after] = [mesh(artifact('1')), mesh(artifact('2'))]
    test.parts.publish([before])
    const hit = await edgeOf(test, [before], pixel(1, -2))
    test.parts.publish([after])
    expect(test.parts.same(before, hit, after, 0)).toBeNull()
    test.parts.follow(before, hit, after)
    await vi.waitFor(() => expect(test.found).toHaveBeenCalledOnce())
    const [on, hits] = test.found.mock.calls[0]!
    expect(on).toBe(after)
    expect(hits).toHaveLength(1)
    expect(hits[0].native).toMatchObject({ kind: 'edge', index: 2 })
  })

  it('is searched further when the body is replaced in the meantime', async () => {
    const test = setup({ '1': square(), '2': square(['x', 'y', 'z', 'w']), '3': square(['x', 'a', 'z', 'w']) })
    const meshes = ['1', '2', '3'].map(letter => mesh(artifact(letter)))
    test.parts.publish([meshes[0]!])
    const hit = await edgeOf(test, [meshes[0]!], pixel(1, -2))
    test.parts.publish([meshes[1]!])
    test.parts.follow(meshes[0]!, hit, meshes[1]!)
    test.parts.publish([mesh(artifact('9'), { entityId: 'entity:other' }), meshes[2]!])
    await vi.waitFor(() => expect(test.found).toHaveBeenCalledOnce())
    const [on, hits] = test.found.mock.calls[0]!
    expect(on).toBe(meshes[2])
    expect(hits[0]).toMatchObject({ meshIndex: 1, native: { index: 1 } })
  })

  it('follows a face of an exact body', async () => {
    const test = setup({ '1': square(), '2': square(['x', 'y', 'z', 'w']) })
    const [before, after] = [mesh(artifact('1')), mesh(artifact('2'))]
    test.parts.publish([after])
    const face = {
      meshIndex: 0,
      triangleIndex: 0,
      faceId: 0,
      point: [0, 0, 0],
      normal: [0, 0, 1],
      barycentric: [1, 0, 0],
      source: null,
      backside: false,
    } as PickHit
    test.parts.follow(before, face, after)
    await vi.waitFor(() => expect(test.found).toHaveBeenCalledOnce())
    expect(test.found.mock.calls[0]![1]).toMatchObject([{ faceId: 0, triangleIndex: 0 }])
    // Faces of a plain mesh have no names.
    test.parts.follow(before, face, mesh(artifact('2'), { faceIdsAuthoritative: false } as Partial<GMesh>))
    await new Promise(resolve => setTimeout(resolve))
    expect(test.found).toHaveBeenCalledOnce()
  })
})
