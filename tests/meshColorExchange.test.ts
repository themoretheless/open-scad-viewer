import { beforeAll, describe, expect, it } from 'vitest'
import { convertMeshFile, exportPolygonMesh, type MeshExportFormat } from '../src/exchange/meshConvert'
import { importMeshFile } from '../src/exchange/meshImport'
import { parseXml } from '../src/exchange/openScadImport/parseXml'
import { threeMfPalettes, threeMfTriangleColor } from '../src/exchange/openScadImport/threeMfColors'
import { warmGeometryKernel } from '../src/kernel/geometry/kernel'
import { createBoxMesh, repairMeshObject, type MeshObject } from '../src/kernel/meshEditing'
import {
  colorsForFile,
  colorsFromFile,
  DEFAULT_FACE_COLOR,
  paintFaces,
  repairedFaceColors,
} from '../src/kernel/meshFaceColors'

const RED = '#ff0000'
const BLUE = '#0080ff'
const GREY = `#${(DEFAULT_FACE_COLOR & 0xffffff).toString(16)}`
const text = (value: string) => new TextEncoder().encode(value)
let box: MeshObject

describe('face colours in mesh files', () => {
  beforeAll(async () => {
    await warmGeometryKernel()
    const plain: MeshObject = { id: 'a', name: 'a', mesh: createBoxMesh([10, 10, 10]), visible: true }
    box = paintFaces(paintFaces(plain, [0, 1, 2], RED), [5, 6], BLUE)
  })

  it.each(['3mf', 'obj', 'ply'] as const)('writes and reads them in %s', async format => {
    const file = await exportPolygonMesh(box.mesh, format, { triangleColors: colorsForFile(box) })
    const back = await importMeshFile(`box.${format}`, file.data)
    expect(back.manifold.after.isManifold).toBe(true)
    expect(back.vertexCount).toBe(box.mesh.positions.length / 3)
    // A file has a colour on every face, so the unpainted ones come back in the editor's grey.
    expect(colorsFromFile(back.triangleColors!)).toEqual(box.faceColors!.map(color => color || GREY))
  })

  it('carries them from one format to another, and drops them where there is no place', async () => {
    const file = await exportPolygonMesh(box.mesh, 'ply', { triangleColors: colorsForFile(box) })
    const via = async (target: MeshExportFormat) => {
      const converted = await convertMeshFile('box.ply', file.data, target)
      return (await importMeshFile(converted.fileName, converted.data)).triangleColors
    }
    expect(colorsFromFile((await via('3mf'))!)).toEqual(box.faceColors!.map(color => color || GREY))
    expect(await via('stl')).toBeUndefined()
  })

  it('leaves files of unpainted meshes as they were', async () => {
    for (const format of ['3mf', 'obj', 'ply'] as const) {
      const plain = await exportPolygonMesh(box.mesh, format)
      const none = await exportPolygonMesh(box.mesh, format, {
        triangleColors: new Uint32Array(box.faceColors!.length),
      })
      expect(none.data).toEqual(plain.data)
      expect(await importMeshFile(`box.${format}`, plain.data)).not.toHaveProperty('triangleColors')
    }
  })

  it('keeps every colour on its own face through the repair of an import', async () => {
    // An open tetrahedron with one face turned over; Full repair flips it back and fills the bottom.
    const v = (p: string) => ['1 0 0', '0 1 0', '0 0 1'].map(color => `v ${p} ${color}`)
    const points = ['0 0 0', '10 0 0', '0 10 0', '0 0 10'].flatMap(v)
    const face = (color: number, ids: number[]) => `f ${ids.map(id => id * 3 + color + 1).join(' ')}`
    const faces = [face(0, [0, 1, 3]), face(1, [1, 3, 2]), face(2, [0, 3, 2])]
    const file = text([...points, ...faces, ''].join('\n'))
    const back = await importMeshFile('open.obj', file, { repair: 'full' })
    expect(back.manifold.after.isManifold).toBe(true)
    expect(back.manifold.repair).toMatchObject({ flippedTriangles: 1, filledTriangles: 1 })
    const height = (t: number) => [0, 1, 2].map(k => back.positions[back.indices[3 * t + k]! * 3 + 2]!)
    const colors = colorsFromFile(back.triangleColors!)
    expect([...colors].sort()).toEqual(['', '#0000ff', '#00ff00', '#ff0000'])
    expect(height(colors.indexOf(''))).toEqual([0, 0, 0])
  })

  it('keeps colours in the repair command of the editor', () => {
    const open: MeshObject = {
      ...box,
      mesh: { positions: box.mesh.positions, indices: box.mesh.indices.slice(3) },
      faceColors: box.faceColors!.slice(1),
    }
    const { mesh, repair } = repairMeshObject(open.mesh)
    const colors = repairedFaceColors(open.faceColors!, repair!.sourceTriangles)
    expect(colors).toHaveLength(mesh.indices.length / 3)
    const count = (list: readonly string[], color: string) => list.filter(entry => entry === color).length
    expect([RED, BLUE].map(color => count(colors, color))).toEqual([2, 2])
    expect(count(colors, '')).toBe(count(open.faceColors!, '') + repair!.filledTriangles)
  })

  it('reads the palettes of the 3MF core and of its materials extension', () => {
    const root = parseXml(
      `<model xmlns="http://schemas.microsoft.com/3dmanufacturing/core/2015/02" xmlns:m="http://schemas.microsoft.com/3dmanufacturing/material/2015/02"><resources>
        <basematerials id="1"><base name="a" displaycolor="#FF0000"/><base name="b" displaycolor="#0080ff80"/></basematerials>
        <m:colorgroup id="5"><m:color color="#00FF00"/><m:color color="oops"/></m:colorgroup>
        <object id="7" pid="1" pindex="1"/><object id="8"/>
        <t/><t p1="0"/><t pid="5" p1="0"/><t pid="5" p1="1"/><t pid="9" p1="0"/><t pid="5" p1="77"/>
      </resources></model>`,
      '3mf',
    )
    const children = root.children[0]!.children
    const palettes = threeMfPalettes(root.children[0]!)
    const [painted, plain] = children.filter(child => child.localName === 'object')
    const colors = (object: typeof painted) =>
      children
        .filter(child => child.localName === 't')
        .map(triangle => threeMfTriangleColor(palettes, object!, triangle))
    expect(colors(painted)).toEqual([0x10080ff, 0x1ff0000, 0x100ff00, 0, 0, 0])
    expect(colors(plain)).toEqual([0, 0, 0x100ff00, 0, 0, 0])
  })
})
