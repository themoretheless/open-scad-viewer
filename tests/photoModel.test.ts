import { expect, it } from 'vitest'
import { photoScadSource } from '../src/app/photogrammetry/export'
import type { PhotoSurface } from '../src/app/photogrammetry/kernel'
import { photoErrorText } from '../src/app/photogrammetry/errors'
import { PhotoInputError } from '../src/app/photogrammetry/input'
import {
  photoFewRegistered,
  photoFitText,
  photoPercent,
  photoSolidDoubts,
  photoWarning,
} from '../src/app/photogrammetry/messages'
import { photoGlb, photoStl } from '../src/app/photogrammetry/modelFiles'
import { rayPoint, rayTriangle } from '../src/app/photogrammetry/picking'
import { FILLED_COLOR, PhotoPreview } from '../src/app/photogrammetry/preview'
import { readPhotoReference } from '../src/app/photogrammetry/reference'
import { parseMillimetres, photoExtent, scaleFromLength } from '../src/app/photogrammetry/size'
import { PHOTO_DOCUMENT_TRIANGLES, type PhotoSolidReport } from '../src/app/photogrammetry/solid'
import { inspectPolygonMesh } from '../src/kernel/geometry/polygon'
import { parseOpenScadProjectSource } from '../src/language/openscadCompiler'

/** Box of 1 x 2 x 3 units; its last corner was not seen in any photo. */
const BOX_TRIANGLES = [
  0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 1, 2, 6, 1, 6, 5, 2, 3, 7, 2, 7, 6, 3, 0,
].concat([4, 3, 4, 7])
const box = () => ({
  positions: [0, 3].flatMap(z => [0, 0, z, 1, 0, z, 1, 2, z, 0, 2, z]),
  colors: new Array<number>(24).fill(100),
  triangles: BOX_TRIANGLES,
  filled: Uint8Array.from([0, 0, 0, 0, 0, 0, 0, 1]),
})
const surface = (): PhotoSurface & { filled: Uint8Array } => box() as unknown as PhotoSurface & { filled: Uint8Array }

it('reads lengths with a comma, a point and spaces, and refuses the rest', () => {
  expect(parseMillimetres('12,5')).toBe(12.5)
  expect(parseMillimetres(' 1 250.25 ')).toBe(1250.25)
  expect(parseMillimetres('1\u00a0250,5')).toBe(1250.5)
  for (const wrong of ['', '0', '-3', '1,2,3', '1.000,5', '12 mm', 'abc', '1e3', 'Infinity']) {
    expect(parseMillimetres(wrong), wrong).toBeNull()
  }
})

it('does not guess what a comma in English text means', () => {
  for (const unclear of ['1,234', '12,500', ' 1,234 ']) expect(parseMillimetres(unclear, true), unclear).toBeNull()
  expect(parseMillimetres('1,234')).toBe(1.234)
  expect(parseMillimetres('1,234.5', true)).toBe(1234.5)
  expect(parseMillimetres('1,234,567', true)).toBe(1234567)
  for (const text of ['12,5', '0,125']) expect(parseMillimetres(text, true)).toBe(parseMillimetres(text))
  // Two numbers with a space between them are not one.
  for (const both of [false, true]) {
    for (const wrong of ['12 5', '1 23', '1 2345', '1,23,456']) expect(parseMillimetres(wrong, both), wrong).toBeNull()
  }
})

it('measures the model and finds the scale from its width', () => {
  expect(photoExtent(box().positions)).toEqual([1, 2, 3])
  expect(scaleFromLength(2, 40)).toBe(20)
  expect(scaleFromLength(2, null)).toBeNull()
  expect(scaleFromLength(0, 40)).toBeNull()
})

it('picks the nearest side of a triangle mesh from any direction', () => {
  const { positions, triangles } = box()
  const hit = rayTriangle({ origin: [0.25, 1.5, 10], direction: [0, 0, -1] }, positions, triangles)!
  const corners = [0, 1, 2].map(corner => triangles[hit.triangle * 3 + corner]!)
  const at = [0, 1, 2].map(axis => corners.reduce((sum, v, k) => sum + positions[v * 3 + axis]! * hit.weights[k]!, 0))
  expect(at[0]).toBeCloseTo(0.25, 12)
  expect(at[1]).toBeCloseTo(1.5, 12)
  expect(at[2]).toBeCloseTo(3, 12)
  expect(rayTriangle({ origin: [5, 5, 10], direction: [0, 0, -1] }, positions, triangles)).toBeNull()
  // A mesh behind the eye is not hit.
  expect(rayTriangle({ origin: [0.25, 1.5, 10], direction: [0, 0, 1] }, positions, triangles)).toBeNull()
})

it('picks a cloud point of the front layer and only among the shown ones', () => {
  const ray = { origin: [0, 0, 0], direction: [0, 0, 1] }
  const points = [0.3, 0, 5, 0.1, 0, 5.5, 0, 0, 20, 0, 0, -5]
  expect(rayPoint(ray, points, 0.5)).toBe(1)
  expect(rayPoint(ray, points, 0.5, 2)).toBe(0)
  expect(rayPoint(ray, points, 0.01)).toBe(2)
  expect(rayPoint({ ...ray, origin: [9, 0, 0] }, points, 0.5)).toBeNull()
})

it('gives picked points in the coordinates of the reconstruction', () => {
  const preview = new PhotoPreview(surface())
  const top = preview.toView([0.5, 1, 3])
  const ray = { origin: [top[0], top[1], top[2] + 50], direction: [0, 0, -1] }
  const hit = preview.pick('solid', ray)!
  expect(hit[0]).toBeCloseTo(0.5, 5)
  expect(hit[1]).toBeCloseTo(1, 5)
  expect(hit[2]).toBeCloseTo(3, 5)
  const corner = preview.toView([1, 2, 3])
  expect(preview.pick('points', { ...ray, origin: [corner[0], corner[1], 90] })).toEqual([1, 2, 3])
  expect(preview.pick('solid', { ...ray, origin: [500, 0, 90] })).toBeNull()
})

it('shows filled in parts as a mesh of another colour', () => {
  const [seen, filled] = new PhotoPreview(surface()).meshes('solid')
  const touching = BOX_TRIANGLES.filter((_, i) => i % 3 === 0 && BOX_TRIANGLES.slice(i, i + 3).includes(7)).length
  expect(filled!.color).toEqual(FILLED_COLOR)
  expect(seen!.color).not.toEqual(FILLED_COLOR)
  // Each keeps some of its own colour where no light falls.
  for (const mesh of [seen!, filled!]) {
    expect(mesh.material).toMatchObject({ shadingModel: 'phong', metallic: 1 })
    mesh.material!.emissive.forEach((value, k) => expect(value / mesh.color[k]!).toBeCloseTo(0.3, 9))
  }
  expect(filled!.indices.length / 3).toBe(touching)
  expect(seen!.indices.length / 3).toBe(12 - touching)
})

it('writes a closed STL in millimetres', async () => {
  const bytes = photoStl(surface(), 10)
  expect(new DataView(bytes.buffer, bytes.byteOffset).getUint32(80, true)).toBe(12)
  const back = await readPhotoReference(new File([bytes as BlobPart], 'photo-body.stl'))
  expect(back.size).toEqual([10, 20, 30])
  // STL repeats the corners of every triangle; equal coordinates are one vertex.
  const known = new Map<string, number>()
  const indices = Uint32Array.from(back.mesh.triangles, corner => {
    const key = back.mesh.positions.slice(corner * 3, corner * 3 + 3).join()
    return known.get(key) ?? (known.set(key, known.size), known.size - 1)
  })
  const positions = Float64Array.from([...known.keys()].flatMap(key => key.split(',').map(Number)))
  expect(known.size).toBe(8)
  const mesh = inspectPolygonMesh({ positions, indices })
  expect(mesh.closed).toBe(true)
  expect(mesh.signedVolumeMm3).toBeCloseTo(6000, 2)
  expect(() => photoStl(surface(), 0)).toThrow('size')
})

/** GLB with one node and four bytes of other data. */
function glb(json: object): Uint8Array {
  const text = JSON.stringify(json)
  const head = new TextEncoder().encode(text + ' '.repeat((4 - (text.length % 4)) % 4))
  const bytes = new Uint8Array(20 + head.length + 12)
  const view = new DataView(bytes.buffer)
  const words = [0x46546c67, 2, bytes.length, head.length, 0x4e4f534a]
  words.forEach((word, i) => view.setUint32(i * 4, word, true))
  bytes.set(head, 20)
  const tail = [4, 0x004e4942, 0x04030201]
  tail.forEach((word, i) => view.setUint32(20 + head.length + i * 4, word, true))
  return bytes
}

it('puts the size of a GLB into metres and keeps the data', () => {
  const source = glb({ asset: { version: '2.0' }, nodes: [{ mesh: 0, translation: [1, 2, 3] }] })
  const scaled = photoGlb(source, 500)
  const view = new DataView(scaled.buffer, scaled.byteOffset, scaled.byteLength)
  const length = view.getUint32(12, true)
  expect(view.getUint32(8, true)).toBe(scaled.length)
  expect(length % 4).toBe(0)
  const json = JSON.parse(new TextDecoder().decode(scaled.subarray(20, 20 + length)))
  expect(json.nodes[0].scale).toEqual([0.5, 0.5, 0.5])
  expect(json.nodes[0].translation).toEqual([0.5, 1, 1.5])
  expect([...scaled.subarray(20 + length)]).toEqual([...source.subarray(source.length - 12)])
  expect(() => photoGlb(source, NaN)).toThrow('size')
})

it('reads a text STL as well and names a broken one', async () => {
  const facet = 'facet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 12.5 0 0\nvertex 0 4 2\nendloop\nendfacet'
  const text = await readPhotoReference(new File([`solid part\n${facet}\nendsolid part`], 'part.stl'))
  expect(text).toMatchObject({ name: 'part.stl', size: [12.5, 4, 2] })
  expect(text.mesh.triangles).toHaveLength(3)
  // A file has no size limit of a document: it is measured, not drawn.
  const count = 250_001
  const large = new DataView(new ArrayBuffer(84 + count * 50))
  large.setUint32(80, count, true)
  for (let t = 0; t < count; t++) {
    large.setFloat32(84 + t * 50 + 24, 5, true)
    large.setFloat32(84 + t * 50 + 40, 7, true)
  }
  const many = await readPhotoReference(new File([large.buffer], 'many.stl'))
  expect(many.mesh.triangles).toHaveLength(count * 3)
  expect(many.size).toEqual([5, 7, 0])
  large.setFloat32(84 + 12, NaN, true)
  await expect(readPhotoReference(new File([large.buffer], 'nan.stl'))).rejects.toThrow('non-finite')
  await expect(readPhotoReference(new File(['hello'], 'bad.stl'))).rejects.toThrow()
})

it('keeps the largest document copy within the syntax limit of the language', () => {
  // Closed ring of quads with every coordinate that can be negative: a minus is a node of its own.
  const around = PHOTO_DOCUMENT_TRIANGLES / 2 / 10
  const positions: number[] = []
  const triangles: number[] = []
  for (let u = 0; u < around; u++) {
    for (let v = 0; v < 10; v++) {
      const [a, b] = [(u / around) * 2 * Math.PI, (v / 10) * 2 * Math.PI]
      const r = 1 + 0.3 * Math.cos(b)
      positions.push(r * Math.cos(a) - 9, r * Math.sin(a) - 9, 0.3 * Math.sin(b) - 9)
      const at = (i: number, j: number) => (i % around) * 10 + (j % 10)
      triangles.push(at(u, v), at(u + 1, v), at(u, v + 1), at(u + 1, v), at(u + 1, v + 1), at(u, v + 1))
    }
  }
  const ring = { positions, triangles, colors: [] } as unknown as PhotoSurface
  expect(triangles.length / 3).toBe(PHOTO_DOCUMENT_TRIANGLES)
  const source = photoScadSource(ring, 120, 10_000_000)
  expect(parseOpenScadProjectSource(`cube(1);\n${source}`)).toHaveLength(2)
})

const report = (change: Partial<PhotoSolidReport> = {}) =>
  ({
    carvedShare: 0.02,
    filledShare: 0.3,
    camerasInside: 0,
    emptyInsideShare: 0,
    bodyVolumes: [1],
    ...change,
  }) as PhotoSolidReport

it('doubts a body only for the named reasons', () => {
  expect(photoSolidDoubts(report(), true)).toEqual([])
  expect(photoSolidDoubts(report({ carvedShare: 0.4 }), true)[0]).toContain('40 % объёма вырезано')
  expect(photoSolidDoubts(report({ filledShare: 0.6 }), false)[0]).toContain('60 % of the surface')
  const all = report({ carvedShare: 1, filledShare: 1, camerasInside: 2, emptyInsideShare: 0.1, bodyVolumes: [2, 1] })
  expect(photoSolidDoubts(all, false)).toHaveLength(5)
})

it('gives advice that fits the photos', () => {
  const body = report({ filledShare: 0.6, base: { normal: [0, 0, 1], offset: 0 } })
  const advice = (context: object) => photoSolidDoubts(body, false, context).join()
  // The underside is always filled in and is no reason for doubt.
  expect(advice({ unseen: 0.4 })).toBe('')
  expect(advice({ unseen: 0.5 })).toContain(
    '50 % of the surface was filled in without photos (not counting the underside)',
  )
  expect(advice({ unseen: 0.5 })).toContain('the other sides')
  expect(advice({ unseen: 0.5, around: true })).toContain('from lower down')
  expect(advice({ unseen: 0.5, around: true, fewPhotos: true })).toContain('all the photos to fit together')
  expect(photoFewRegistered(2, 12, true)).toContain('только 2 из 12 снимков')
  expect(photoFewRegistered(9, 12, true)).toBeNull()
})

it('never rounds a share to all or nothing', () => {
  const shares = [0, 0.00001, 0.004, 0.05, 0.3, 0.985, 0.994, 0.99999, 1]
  expect(shares.map(share => photoPercent(share, false))).toEqual(
    ['0', '< 0.1', '0.4', '5', '30', '99', '99.4', '99.9', '100'].map(text => `${text} %`),
  )
  expect(photoPercent(0.994, true)).toBe('99,4 %')
})

it('explains known errors in Russian', () => {
  for (const message of [
    'Could not initialize 3D: use sharper overlapping views with camera translation',
    'Photo result exceeds transport limits; use fewer photos or lower depth resolution',
    'Insufficient multi-view depth agreement; only sparse reconstruction is available',
    'STL contains no non-degenerate triangles.',
    'The STL file exceeds 64 MiB',
  ]) {
    expect(photoErrorText(message, true)).toMatch(/^[А-Я]/)
    expect(photoErrorText(new Error(message), false)).toBe(message)
  }
  expect(photoErrorText(new PhotoInputError('decode', 'a.heic'), true)).toContain('a.heic: снимок не открывается')
  expect(photoErrorText('Something rare', true)).toBe('Something rare')
})

it('says in plain words what failed and how good a fit is', () => {
  expect(photoWarning({ type: 'warning', stage: 'solid', message: 'No plane' }, true)).toBe(
    'Замкнуть тело не удалось. Поверхность сохранена. (No plane)',
  )
  expect(photoWarning({ type: 'warning', message: 'WebGPU sweep unavailable: x' }, false)).toContain('processor')
  expect(photoWarning({ type: 'warning', message: 'Other' }, false)).toBe('Other')
  expect(photoFitText('reliable', false)).toBe('The fit is reliable.')
  for (const status of ['unchecked', 'ambiguous', 'poor', 'scale-at-limit', 'not-converged'] as const) {
    expect(photoFitText(status, false)).not.toContain('reliable')
  }
})
