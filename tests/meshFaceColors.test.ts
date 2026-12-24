import { beforeAll, describe, expect, it } from 'vitest'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import {
  booleanMeshObjectsDetailed,
  createBoxMesh,
  deleteFaces,
  joinMeshes,
  parseMeshDocument,
  separateFaces,
  transformMesh,
  type MeshObject,
} from '../src/kernel/meshEditing'
import type { PolygonMesh } from '../src/kernel/geometry/polygon'
import {
  colorsFromIds,
  faceColorIds,
  joinFaceColors,
  paintFaces,
  settleFaceColors,
  splitFaceColors,
} from '../src/kernel/meshFaceColors'
import { stringifyMeshJson } from '../src/exchange/meshJson'

const RED = '#ff0000'
const BLUE = '#0000ff'
const box = (id: string, size: number, at = 0): MeshObject => ({
  id,
  name: id,
  mesh: transformMesh(createBoxMesh([size, size, size]), [at, at, at], 0, 1),
  visible: true,
})
const corner = (mesh: PolygonMesh, i: number) => [0, 1, 2].map(k => mesh.positions[mesh.indices[i]! * 3 + k]!)
/** Triangles as their corner coordinates, to follow one through an edit. */
const shapes = (mesh: PolygonMesh) =>
  Array.from({ length: mesh.indices.length / 3 }, (_, t) =>
    [0, 1, 2].map(k => corner(mesh, 3 * t + k).join()).join(' '),
  )
function areas(mesh: PolygonMesh, colors: string[]) {
  const sums: Record<string, number> = {}
  colors.forEach((color, t) => {
    const [a, b, c] = [0, 1, 2].map(k => corner(mesh, 3 * t + k)) as [number[], number[], number[]]
    const [u, v] = [b, c].map(p => p.map((x, k) => x - a[k]!)) as [number[], number[]]
    const area =
      Math.hypot(u[1]! * v[2]! - u[2]! * v[1]!, u[2]! * v[0]! - u[0]! * v[2]!, u[0]! * v[1]! - u[1]! * v[0]!) / 2
    sums[color] = (sums[color] ?? 0) + area
  })
  return sums
}

describe('face colours of the mesh editor', () => {
  beforeAll(warmGeometryKernel)

  it('keeps the colour of every face through a cut', () => {
    const a = paintFaces(box('a', 20), [], RED)
    const b = paintFaces(box('b', 20, 10), [], BLUE)
    const { palette, faceIds } = faceColorIds(a, b)!
    const cut = booleanMeshObjectsDetailed(a.mesh, b.mesh, 'difference', undefined, { faceIds })
    const sums = areas(cut.mesh, colorsFromIds(palette, cut.faceIds!))
    // A 10 mm corner leaves the red box, and the cut shows three blue 10 x 10 walls.
    expect(Object.keys(sums).sort()).toEqual([BLUE, RED])
    expect(sums[RED]).toBeCloseTo(6 * 400 - 300, 6)
    expect(sums[BLUE]).toBeCloseTo(300, 6)
  })

  it('asks the kernel for ids only when something is painted', () => {
    expect(faceColorIds(box('a', 20), box('b', 20))).toBeUndefined()
    expect(booleanMeshObjectsDetailed(box('a', 20).mesh, box('b', 20, 10).mesh, 'union').faceIds).toBeUndefined()
    const wrong: [Uint32Array, Uint32Array] = [new Uint32Array(3), new Uint32Array(12)]
    expect(() =>
      booleanMeshObjectsDetailed(box('a', 20).mesh, box('b', 20, 10).mesh, 'union', undefined, { faceIds: wrong }),
    ).toThrow('faceIds')
  })

  it('follows deleted, separated and joined triangles', () => {
    const a = paintFaces(box('a', 20), [0, 5], RED)
    const painted = shapes(a.mesh).filter((_, t) => a.faceColors![t] === RED)
    const redShapes = (mesh: PolygonMesh, colors: string[]) => shapes(mesh).filter((_, t) => colors[t] === RED)
    const [kept, taken] = splitFaceColors(a, [5, 7])
    expect(redShapes(deleteFaces(a.mesh, [5, 7]), kept)).toEqual([painted[0]])
    const parts = separateFaces(a.mesh, [5, 7])
    expect(redShapes(parts.kept, kept)).toEqual([painted[0]])
    expect(redShapes(parts.separated, taken)).toEqual([painted[1]])
    const b = box('b', 5, 30)
    expect(redShapes(joinMeshes([a.mesh, b.mesh]), joinFaceColors(a, b))).toEqual(painted)
  })

  it('saves colours, refuses damaged ones and drops a list that no longer fits', () => {
    const a = paintFaces(box('a', 20), [3], RED)
    const text = stringifyMeshJson({ version: 1, objects: [a] })
    expect(parseMeshDocument(text).objects[0]!.faceColors).toEqual(a.faceColors)
    expect(() => parseMeshDocument(text.replace(RED, 'url(x)'))).toThrow('colours')
    expect(paintFaces(a, [], '').faceColors).toBeUndefined()
    const document = { version: 1 as const, objects: [{ ...a, faceColors: [RED] }] }
    expect(settleFaceColors(document)).toBe(true)
    expect(document.objects[0]!.faceColors).toBeUndefined()
    expect(settleFaceColors({ version: 1, objects: [a] })).toBe(false)
  })
})
