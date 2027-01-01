import { readFileSync } from 'node:fs'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import { photoCanAppend, photoScadSource } from '../src/app/photogrammetry/export'
import { PhotogrammetryKernel } from '../src/app/photogrammetry/kernel'
import type { PhotoMesh, PhotoPose } from '../src/app/photogrammetry/measure'
import {
  MIN_PHOTO_DOCUMENT_TRIANGLES,
  PHOTO_DOCUMENT_TRIANGLES,
  photoDocumentTriangles,
  unpackFilled,
  type PhotoSolid,
  type PhotoTexture,
} from '../src/app/photogrammetry/solid'
import type {
  PhotoMeasureRequest,
  PhotoWorkerEvent,
  PhotoWorkerRequest,
} from '../src/app/photogrammetry/workerProtocol'
import { MAX_WORKSPACE_SOURCE_LENGTH } from '../src/app/workspaceSourceLimits'
import { parseOpenScadProjectSource } from '../src/language/openscadCompiler'
import { SCENE_LENS, scenePhotos } from './support/photoScene'

const module = new WebAssembly.Module(readFileSync('public/wasm/photogrammetry.wasm'))
afterEach(() => vi.unstubAllGlobals())

/** The real Worker code with the real kernel; only the message port is replaced. */
async function work(request: PhotoWorkerRequest | PhotoMeasureRequest): Promise<PhotoWorkerEvent[]> {
  const events: PhotoWorkerEvent[] = []
  const port = {
    onmessage: null as ((event: { data: unknown }) => Promise<void> | void) | null,
    postMessage: (event: PhotoWorkerEvent, transfer: Transferable[]) => {
      events.push(structuredClone(event, { transfer }))
    },
  }
  vi.resetModules()
  vi.stubGlobal('self', port)
  await import('../src/workers/photogrammetry.worker')
  await port.onmessage!({ data: request })
  return events
}
const resultOf = <T extends PhotoWorkerEvent['type']>(events: PhotoWorkerEvent[], type: T) =>
  events.find((event): event is Extract<PhotoWorkerEvent, { type: T }> => event.type === type)

/** The JSON part of a GLB file, after checking its frame. */
function glbJson(glb: Uint8Array) {
  const view = new DataView(glb.buffer, glb.byteOffset, glb.byteLength)
  expect(new TextDecoder().decode(glb.subarray(0, 4))).toBe('glTF')
  expect(view.getUint32(8, true)).toBe(glb.byteLength)
  return JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + view.getUint32(12, true))))
}

describe('a body from photos', () => {
  let events: PhotoWorkerEvent[]
  let solid: PhotoSolid
  let texture: PhotoTexture
  beforeAll(async () => {
    events = await work({
      module,
      images: scenePhotos(),
      dense: true,
      resolution: 128,
      solid: { base: 'estimate', cells: 96 },
      texture: { maxSide: 1024 },
    })
    solid = resultOf(events, 'solid')!.result
    texture = resultOf(events, 'texture')!.result
  }, 600_000)

  it('reports every stage and leaves no warning', () => {
    const stages = events.flatMap(event => (event.type === 'stage' ? [event.stage] : []))
    expect(stages).toEqual(['cameras', 'depth', 'solid', 'texture'])
    expect(events.map(event => event.type)).toEqual([
      'stage',
      'sparse',
      'stage',
      'surface',
      'stage',
      'solid',
      'stage',
      'texture',
      'done',
    ])
    const done = resultOf(events, 'done')!
    expect(done.timings.solidMs).toBeGreaterThan(0)
    expect(done.timings.textureMs).toBeGreaterThan(0)
  })

  it('closes the half ball and tells what it filled in', () => {
    expect(photoCanAppend(resultOf(events, 'surface')!.result)).toBe(false)
    expect(photoCanAppend(solid)).toBe(true)
    expect(solid.filled).toHaveLength(solid.positions.length / 3)
    expect(solid.colors).toHaveLength(solid.positions.length)
    // The underside is a third of the skin of a half ball.
    expect(solid.report.filledShare).toBeGreaterThan(0.25)
    expect(solid.report.filledShare).toBeLessThan(0.5)
    expect(solid.report.base!.normal).toHaveLength(3)
    expect(solid.report.bodyVolumes).toHaveLength(1)
    // Volume and area of a half ball belong together whatever the unit is.
    const { volume, area } = solid.report
    expect((36 * Math.PI * volume ** 2) / area ** 3).toBeCloseTo(16 / 27, 1)
  })

  it('has a valid small copy that fits into the document', () => {
    const document = solid.documentSurface!
    expect(document.triangles.length / 3).toBeLessThanOrEqual(PHOTO_DOCUMENT_TRIANGLES)
    expect(photoCanAppend(document)).toBe(true)
    const source = photoScadSource(solid, 120, MAX_WORKSPACE_SOURCE_LENGTH)
    expect(source.length).toBeLessThan(200 + 38 * PHOTO_DOCUMENT_TRIANGLES)
  })

  it('puts the photos on the body', () => {
    expect(texture.source).toBe('solid')
    expect(Math.max(texture.width, texture.height)).toBeLessThanOrEqual(1024)
    expect(texture.report.gains).toHaveLength(20)
    const json = glbJson(texture.glb)
    expect(json.images[0].mimeType).toBe('image/png')
    expect(json.accessors[2].count).toBe(solid.triangles.length)
  })
})

describe('a surface too large for one answer', () => {
  it('comes whole, with a body and a texture', async () => {
    const images = scenePhotos()
    const asked = { module, images, dense: true, resolution: 192, densePreset: 'accurate' } as const
    const events = await work({ ...asked, solid: { base: 'estimate' }, texture: {} })
    expect(events.filter(event => event.type === 'warning' || event.type === 'error')).toEqual([])
    const surface = resultOf(events, 'surface')!.result
    const vertices = surface.positions.length / 3
    // Four items for every vertex, color and triangle; the plain answer holds 4,000,000.
    expect(4 * (2 * vertices + surface.triangles.length / 3)).toBeGreaterThan(4_000_000)
    expect(surface.colors).toHaveLength(vertices * 3)
    expect(surface.positions.every(Number.isFinite)).toBe(true)
    expect(surface.triangles.every(corner => corner < vertices)).toBe(true)
    expect(surface.denseDiagnostics!.preset).toBe('accurate')
    expect(photoCanAppend(resultOf(events, 'solid')!.result)).toBe(true)
    expect(resultOf(events, 'texture')!.result.source).toBe('solid')
  }, 600_000)
})

describe('optional steps that fail', () => {
  const photos = { module, images: [], dense: true, resolution: 128 }
  it('keeps the dense surface and names the step', async () => {
    const mesh = { positions: new Float64Array(9), colors: new Uint8Array(9), triangles: new Uint32Array([0, 1, 2]) }
    const fail = (message: string) => () => {
      throw new Error(message)
    }
    const kernel = PhotogrammetryKernel.prototype
    const spies: { mockRestore(): void }[] = [
      vi
        .spyOn(kernel, 'sparse')
        .mockImplementation(() => ({ ...structuredClone(mesh), cameras: [], inputImages: 0, reprojectionRmse: 0 })),
      vi.spyOn(kernel, 'dense').mockImplementation(() => structuredClone(mesh)),
      vi.spyOn(kernel, 'compact').mockImplementation(() => structuredClone(mesh)),
    ]
    vi.doMock('../src/app/photogrammetry/kernel', () => ({ PhotogrammetryKernel }))
    try {
      // The real kernel has no surface here, so both steps fail on their own.
      const events = await work({ ...photos, solid: { base: 'none' }, texture: {} })
      expect(resultOf(events, 'surface')!.result.triangles).toHaveLength(3)
      expect(events.filter(event => event.type === 'warning')).toEqual([
        { type: 'warning', stage: 'solid', message: 'Build a surface first' },
        { type: 'warning', stage: 'texture', message: 'Build a surface first' },
      ])
      expect(events.at(-1)!.type).toBe('done')
      // A body without a small copy is still a body.
      const report = {} as PhotoSolid['report']
      const filled = new Uint8Array(3)
      spies.push(
        vi.spyOn(kernel, 'solid').mockReturnValue({ ...structuredClone(mesh), filled, report }),
        vi.spyOn(kernel, 'solidDocument').mockImplementation(fail('No valid body')),
      )
      const closed = await work({ ...photos, solid: { base: 'none', documentTriangles: 500 } })
      expect(kernel.solidDocument).toHaveBeenCalledWith(500)
      expect(resultOf(closed, 'solid')!.result).not.toHaveProperty('documentSurface')
      expect(resultOf(closed, 'warning')).toEqual({ type: 'warning', stage: 'document', message: 'No valid body' })
      // Nothing to close or to paint without a surface.
      vi.mocked(kernel.dense).mockImplementation(fail('No depth'))
      const empty = await work({ ...photos, solid: { base: 'none' }, texture: {} })
      expect(empty.filter(event => event.type === 'stage')).toHaveLength(2)
    } finally {
      for (const spy of spies) spy.mockRestore()
      vi.doUnmock('../src/app/photogrammetry/kernel')
    }
  })

  it('sizes the copy by the room in the document', () => {
    expect(photoDocumentTriangles(MAX_WORKSPACE_SOURCE_LENGTH)).toBe(PHOTO_DOCUMENT_TRIANGLES)
    expect(photoDocumentTriangles(38_200)).toBe(1000)
    for (const small of [0, -5, NaN]) expect(photoDocumentTriangles(small)).toBe(MIN_PHOTO_DOCUMENT_TRIANGLES)
    expect([...unpackFilled([0x8000_0001, 2], 34)].flatMap((bit, i) => (bit ? [i] : []))).toEqual([0, 31, 33])
  })
})

describe('measurements without photos', () => {
  const body: PhotoMesh = {
    positions: new Float32Array([0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0, 1]),
    triangles: new Uint32Array([0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3]),
  }
  const pose: PhotoPose = {
    scale: 25,
    rotation: [
      [0, -1, 0],
      [1, 0, 0],
      [0, 0, 1],
    ],
    translation: [5, -1, 0.5],
  }
  const move = (p: number[]) =>
    pose.rotation.map(
      (row, k) => pose.scale * (row[0]! * p[0]! + row[1]! * p[1]! + row[2]! * p[2]!) + pose.translation[k]!,
    )
  const corners = [0, 3, 6, 9].map(i => [...body.positions.slice(i, i + 3)])
  const reference: PhotoMesh = { positions: Float64Array.from(corners.flatMap(move)), triangles: body.triangles }

  it('finds the size and the place of a reference mesh', async () => {
    const options = { fit: 'similarity', tolerance: 0.01 } as const
    const events = await work({ module, measure: 'compare', surface: body, reference, options })
    expect(events.map(event => event.type)).toEqual(['stage', 'comparison', 'done'])
    const { fit, surfaceToReference, referenceToSurface } = resultOf(events, 'comparison')!.result
    expect(fit.status).toBe('reliable')
    expect(fit.transform.scale).toBeCloseTo(25, 3)
    expect(surfaceToReference.maximum).toBeLessThan(0.01)
    expect(referenceToSurface.withinTolerance).toBe(referenceToSurface.samples)
  })

  it('measures a part where the whole fits', async () => {
    const options = { fit: 'similarity', tolerance: 0.01 } as const
    const part = body.triangles.slice(0, 3)
    const events = await work({ module, measure: 'compare', surface: body, part, reference, options })
    const { fit, surfaceToReference, referenceToSurface } = resultOf(events, 'comparison')!.result
    expect(fit.status).toBe('reliable')
    expect(surfaceToReference.maximum).toBeLessThan(0.01)
    // The top of the reference is one unit of the body away from the part.
    expect(referenceToSurface.maximum).toBeGreaterThan(20)
    expect(referenceToSurface.maximum).toBeLessThan(26)
  })

  it('measures at a given pose, and frees its buffers when it fails', () => {
    const kernel = new PhotogrammetryKernel(module)
    const result = kernel.compare(body, reference, { fit: 'none', start: pose })
    expect(result.fit.status).toBe('not-fitted')
    expect(result.fit.inlierRms).toBeNull()
    expect(result.surfaceToReference.rms).toBeLessThan(1e-9)
    const marks = { surface: corners.slice(0, 3), reference: corners.slice(0, 3).map(move) } as never
    expect(kernel.compare(body, reference, { fit: 'similarity', startPoints: marks }).fit.keptStart).toBe(true)
    const wrong = { ...body, triangles: new Uint32Array([0, 1, 9]) }
    expect(() => kernel.compare(wrong, reference, { fit: 'rigid' })).toThrow(/wrong index/)
    expect(() => kernel.compare(body, { ...body, triangles: new Uint32Array() }, { fit: 'rigid' })).toThrow(
      /three numbers/,
    )
    const memory = (kernel as unknown as { wasm: { memory: WebAssembly.Memory } }).wasm.memory
    const large = { positions: new Float64Array(3_000_000), triangles: new Uint32Array([0, 1, 9]) }
    const big = (times: number) => {
      for (let i = 0; i < times; i++) expect(() => kernel.compare(large, large, { fit: 'rigid' })).toThrow()
      return memory.buffer.byteLength
    }
    expect(big(6)).toBe(big(2))
  })

  it('takes the scale from measured lengths and names a wrong one', async () => {
    const along = (x: number, distance: number) => ({ from: [0, 0, 0], to: [x, 0, 0], distance }) as const
    const distances = [along(1, 25.01), along(2, 50), along(3, 74.99), along(4, 100.01), along(5, 215)]
    const events = await work({ module, measure: 'scale', distances })
    expect(events.map(event => event.type)).toEqual(['stage', 'scale', 'done'])
    expect(resultOf(events, 'scale')!.result.suspect).toBe(4)
    const one = new PhotogrammetryKernel(module).scale([along(2, 50)])
    expect(one).toEqual({ scale: 25, standardError: null, residuals: [0], rmsResidual: 0, suspect: null })
    const failed = await work({ module, measure: 'scale', distances: [] })
    expect(failed.at(-1)).toMatchObject({ type: 'error', message: expect.stringMatching(/known distances/) })
  })

  it('finds a small copy where plain merging makes the surface cross itself', () => {
    const kernel = new PhotogrammetryKernel(module)
    for (const photo of scenePhotos().slice(0, 16)) kernel.add({ ...photo, focal: SCENE_LENS.focal })
    kernel.sparse()
    kernel.dense(128)
    const body = kernel.solid('estimate')
    const copy = kernel.solidDocument()
    expect(copy.triangles.length / 3).toBeLessThanOrEqual(PHOTO_DOCUMENT_TRIANGLES)
    expect(photoCanAppend(copy)).toBe(true)
    const source = photoScadSource({ ...body, documentSurface: copy }, 60, MAX_WORKSPACE_SOURCE_LENGTH)
    expect(parseOpenScadProjectSource(source)).toHaveLength(1)
  }, 600_000)
})
