import type { PhotoCalibrationGroup, PhotoMeasuredInput } from './calibration'
import { encodeBinary, type BinaryTripleHints } from '../../core/valueBinaryCodec'
import { decodePacked, writeLinear } from '../../kernel/wasmHost'
import type { WgslVariant } from '../../render/webgpuFeatures'
import {
  photoMeshBytes,
  type PhotoCompareOptions,
  type PhotoComparison,
  type PhotoKnownDistance,
  type PhotoMesh,
  type PhotoScaleEstimate,
} from './measure'
import {
  PHOTO_ATLAS_SIDE,
  PHOTO_DOCUMENT_TRIANGLES,
  PHOTO_SOLID_CELLS,
  unpackFilled,
  type PhotoAtlasReport,
  type PhotoSolid,
  type PhotoSolidBase,
  type PhotoSolidReport,
  type PhotoTexture,
} from './solid'

/** Geometry fields written by the Rust adapter as numeric triples decode into flat typed arrays. */
const SURFACE_TRIPLES: BinaryTripleHints = { positions: 'f64', colors: 'u8', triangles: 'u32' }

export interface PhotoPixels {
  width: number
  height: number
  focal: number
  rgb: Uint8Array
  calibration?: PhotoMeasuredInput
}

export interface PhotoImageReport {
  image: number
  features: number
  candidateCorrespondences: number
  acceptedObservations: number
  conflictingMatches: number
  poseAttempts: number
  registered: boolean
  reason: string
  /** Agreement with points that only the other photos fix. */
  poseCheck?: {
    status: 'consistent' | 'inconsistent' | 'insufficient' | 'missing'
    checks: number
    medianResidual: number | null
  }
}

export interface PhotoSeedTrialReport {
  pair: [number, number]
  registeredImages: number
  points: number
  reprojectionRmse: number | null
  error: string | null
}

export interface PhotoBundleReport {
  initialCost: number
  finalCost: number
  iterations: number
  acceptedSteps: number
  observations: number
}

export interface PhotoCalibrationProvenance {
  image: number
  mode: 'focal-hint' | 'measured-brown'
  group?: PhotoCalibrationGroup
  sourceSize?: [number, number]
  inputSize: [number, number]
  output: { width: number; height: number; focal: number; cx: number; cy: number }
  zoom?: number
  outputFovDegrees?: [number, number]
  resampled: boolean
  borderPolicy?: 'fully-valid'
}

/** Lens found from the photos themselves, by group of photos taken alike. */
export interface PhotoSelfCalibration {
  groups: {
    images: number[]
    applied: boolean
    initialFocal: number
    focal: number
    focalDeviation: number | null
    k1: number
    k2: number
    distortionDeviation: number | null
  }[]
  initialRmse: number
  rmse: number
}

export interface PhotoDiagnostics {
  selfCalibration?: PhotoSelfCalibration
  calibrations?: PhotoCalibrationProvenance[]
  images: PhotoImageReport[]
  initialPair: number[] | null
  seedPairsTested: number
  seedTrials?: PhotoSeedTrialReport[]
  matchingRequests: number
  computedPairs: number
  bundleRuns: PhotoBundleReport[]
  warnings: string[]
}

export type PhotoDensePreset = 'baseline' | 'accurate' | 'slanted-plane' | 'dual-scale-volume'

export interface PhotoDenseDiagnostics {
  preset?: PhotoDensePreset
  patchRadius?: number
  depthHypotheses?: number
  evaluatedHypotheses?: number
  evaluatedSourcePatches?: number
  sampledSourcePixels?: number
  estimatedMaps: number
  selectedSourcePairs: number
  photometricSamples: number
  consistentSamples: number
  rejectedInconsistentSamples: number
  fusedSamples: number
  vertices: number
  triangles: number
  viewReports: {
    image: number
    sourceImages: number[]
    photometricSamples: number
    consistentSamples: number
  }[]
}

export interface PhotoSurface {
  denseDiagnostics?: PhotoDenseDiagnostics
  positions: Float64Array
  colors: Uint8Array
  triangles: Uint32Array
  documentSurface?: PhotoSurface
}

export interface PhotoCamera {
  image: number
  rotation: number[][]
  translation: number[]
  focal: number
  cx: number
  cy: number
}

export interface PhotoReconstruction extends PhotoSurface {
  diagnostics?: PhotoDiagnostics
  cameras: PhotoCamera[]
  inputImages: number
  reprojectionRmse: number
}

/** Lens in pixels of the photos given to the kernel. */
export interface PhotoChessboardLens {
  width: number
  height: number
  fx: number
  fy: number
  cx: number
  cy: number
  k1: number
  k2: number
  k3: number
  p1: number
  p2: number
  rms: number
  /** Corner error of every photo, null where the whole board was not found. */
  photoRms: (number | null)[]
}

interface Exports extends WebAssembly.Exports {
  memory: WebAssembly.Memory
  photo_alloc(size: number): number
  photo_free(pointer: number, size: number): void
  photo_add(width: number, height: number, focal: number, pointer: number, size: number): bigint
  photo_add_calibrated(
    width: number,
    height: number,
    focal: number,
    pointer: number,
    size: number,
    calibrationPointer: number,
    calibrationSize: number,
  ): bigint
  photo_chessboard(columns: number, rows: number): bigint
  photo_dense(resolution: number, preset: number): bigint
  photo_dense_prepare(resolution: number, preset: number): bigint
  photo_dense_finish(pointer: number, size: number): bigint
  photo_sparse_prepare(): bigint
  photo_sparse_finish(pointer: number, size: number): bigint
  photo_solid(cells: number, base: number): bigint
  photo_solid_compact(maxTriangles: number): bigint
  photo_atlas(maxSide: number): bigint
  photo_mesh_alloc(size: number): number
  photo_compare(
    surfacePointer: number,
    surfaceSize: number,
    referencePointer: number,
    referenceSize: number,
    optionsPointer: number,
    optionsSize: number,
  ): bigint
  photo_scale(pointer: number, size: number): bigint
  photo_run(action: number, resolution: number): bigint
}

/** Positions (f64), triangles (u32) and colors (u8), one after another. */
interface LargeGeometry {
  ptr: number
  len: number
  vertices: number
  triangles: number
}

type Response<T> = { ok: true; value: T } | { ok: false; message: string }

/** Owns a single WASM instance. The Worker owns its lifetime and cancellation. */
export class PhotogrammetryKernel {
  private readonly wasm: Exports

  constructor(module: WebAssembly.Module) {
    this.wasm = new WebAssembly.Instance(module).exports as Exports
  }

  private response<T>(packed: bigint): T {
    const result = decodePacked<Response<T>>(
      this.wasm.memory,
      (pointer, size) => this.wasm.photo_free(pointer, size),
      packed,
      SURFACE_TRIPLES,
    )
    if (!result.ok) throw new Error(result.message)
    return result.value
  }

  /** Copies a raw result out and releases its kernel buffer. */
  private takePayload({ ptr, len }: { ptr: number; len: number }): Uint8Array<ArrayBuffer> {
    const payload = new Uint8Array(len)
    payload.set(new Uint8Array(this.wasm.memory.buffer, ptr, len))
    this.wasm.photo_free(ptr, len)
    return payload
  }

  /** A surface whose geometry may have come in a buffer of its own, being too large for the answer. */
  private surface<T extends PhotoSurface>(packed: bigint): T {
    const { geometry, ...rest } = this.response<T & { geometry?: LargeGeometry }>(packed)
    if (!geometry) return rest as unknown as T
    const { buffer } = this.takePayload(geometry)
    const triangles = geometry.vertices * 24
    const colors = triangles + geometry.triangles * 12
    return {
      ...rest,
      positions: new Float64Array(buffer.slice(0, triangles)),
      triangles: new Uint32Array(buffer.slice(triangles, colors)),
      colors: new Uint8Array(buffer.slice(colors)),
    } as unknown as T
  }

  add(image: PhotoPixels): number {
    const { width, height, focal, rgb } = image
    if (
      !Number.isInteger(width) ||
      !Number.isInteger(height) ||
      width < 48 ||
      height < 48 ||
      width > 2048 ||
      height > 2048 ||
      rgb.length !== width * height * 3 ||
      !Number.isFinite(focal)
    ) {
      throw new Error('Invalid photo dimensions')
    }
    const metadata = image.calibration ? encodeBinary(image.calibration) : undefined
    if (metadata && metadata.length > 16 * 1024) throw new Error('Calibration metadata exceeds 16 KiB')
    const pointer = this.wasm.photo_alloc(rgb.length)
    if (!pointer) throw new Error('Photo allocation failed')
    let calibrationPointer = 0
    // photo_add/photo_add_calibrated consume the rgb buffer on any outcome
    // (owned and released by Rust); only free it if the call never happened.
    let consumed = false
    try {
      if (metadata) {
        calibrationPointer = this.wasm.photo_alloc(metadata.length)
        if (!calibrationPointer) throw new Error('Calibration allocation failed')
        // Allocation may grow WASM memory; create views only afterwards.
        new Uint8Array(this.wasm.memory.buffer, calibrationPointer, metadata.length).set(metadata)
      }
      new Uint8Array(this.wasm.memory.buffer, pointer, rgb.length).set(rgb)
      const packed = metadata
        ? this.wasm.photo_add_calibrated(width, height, focal, pointer, rgb.length, calibrationPointer, metadata.length)
        : this.wasm.photo_add(width, height, focal, pointer, rgb.length)
      consumed = true
      return this.response<number>(packed)
    } finally {
      if (calibrationPointer && metadata) this.wasm.photo_free(calibrationPointer, metadata.length)
      if (!consumed) this.wasm.photo_free(pointer, rgb.length)
    }
  }

  /** Lens of the added photos of a printed chessboard, by its inner corners. */
  chessboard(columns: number, rows: number): PhotoChessboardLens {
    return this.response<PhotoChessboardLens>(this.wasm.photo_chessboard(columns, rows))
  }

  sparse(): PhotoReconstruction {
    return this.response<PhotoReconstruction>(this.wasm.photo_run(1, 0))
  }

  dense(resolution = 128, preset: PhotoDensePreset = 'baseline'): PhotoSurface {
    if (preset === 'baseline') return this.surface<PhotoSurface>(this.wasm.photo_run(2, resolution))
    if (preset === 'accurate') return this.surface<PhotoSurface>(this.wasm.photo_dense(resolution, 3))
    if (preset === 'slanted-plane') return this.surface<PhotoSurface>(this.wasm.photo_dense(resolution, 1))
    if (preset === 'dual-scale-volume') return this.surface<PhotoSurface>(this.wasm.photo_dense(resolution, 2))
    throw new Error('Unknown dense reconstruction preset')
  }

  compact(): PhotoSurface {
    return this.response<PhotoSurface>(this.wasm.photo_run(3, 0))
  }

  report(): PhotoDiagnostics | null {
    return this.response<PhotoDiagnostics | null>(this.wasm.photo_run(4, 0))
  }

  /**
   * Browser WebGPU sweep, stage 1: returns the packed shader payload and WGSL
   * text, or null when the request is ineligible for the GPU path.
   */
  densePrepare(
    resolution: number,
    preset: PhotoDensePreset = 'baseline',
  ): { payload: Uint8Array; wgsl: string; wgslVariants?: WgslVariant[] | undefined } | null {
    const presetCode =
      preset === 'accurate' ? 3 : preset === 'slanted-plane' ? 1 : preset === 'dual-scale-volume' ? 2 : 0
    const decoded = decodePacked<
      Response<{ ptr: number; len: number; wgsl: string; wgslVariants?: WgslVariant[] } | null>
    >(
      this.wasm.memory,
      (pointer, size) => this.wasm.photo_free(pointer, size),
      this.wasm.photo_dense_prepare(resolution, presetCode),
    )
    if (!decoded.ok) throw new Error(decoded.message)
    if (decoded.value === null) return null
    const payload = this.takePayload(decoded.value)
    return { payload, wgsl: decoded.value.wgsl, wgslVariants: decoded.value.wgslVariants }
  }

  /** Stage 2: uploads host-computed scores (ownership moves to the kernel). */
  denseFinish(scores: Float32Array): PhotoSurface {
    const bytes = new Uint8Array(scores.buffer, scores.byteOffset, scores.byteLength)
    const pointer = writeLinear(this.wasm.memory, len => this.wasm.photo_alloc(len), bytes)
    if (!pointer) throw new Error('Score allocation failed')
    // photo_dense_finish consumes the buffer on any outcome; never freed here.
    return this.surface<PhotoSurface>(this.wasm.photo_dense_finish(pointer, bytes.length))
  }

  /**
   * Browser WebGPU sparse matching, stage 1: returns the packed MAT1 payload
   * and WGSL text, or null when ineligible for the GPU path (caller then uses
   * the plain sparse()).
   */
  sparsePrepare(): { payload: Uint8Array; wgsl: string } | null {
    const decoded = decodePacked<Response<{ ptr: number; len: number; wgsl: string } | null>>(
      this.wasm.memory,
      (pointer, size) => this.wasm.photo_free(pointer, size),
      this.wasm.photo_sparse_prepare(),
    )
    if (!decoded.ok) throw new Error(decoded.message)
    if (decoded.value === null) return null
    const payload = this.takePayload(decoded.value)
    return { payload, wgsl: decoded.value.wgsl }
  }

  /** Stage 2: uploads the browser-matched pair bytes (ownership moves to the kernel). */
  sparseFinish(matched: Uint8Array): PhotoReconstruction {
    const pointer = writeLinear(this.wasm.memory, len => this.wasm.photo_alloc(len), matched)
    if (!pointer) throw new Error('Match response allocation failed')
    // photo_sparse_finish consumes the buffer on any outcome; never freed here.
    return this.response<PhotoReconstruction>(this.wasm.photo_sparse_finish(pointer, matched.length))
  }

  /**
   * Closes the dense surface into a solid body, which stays in the kernel for
   * solidDocument() and texture(). Without a body the dense surface is kept.
   */
  solid(base: PhotoSolidBase = 'none', cells = PHOTO_SOLID_CELLS): PhotoSolid {
    const { filled, ...solid } = this.surface<PhotoSurface & { filled: number[]; report: PhotoSolidReport }>(
      this.wasm.photo_solid(cells, base === 'estimate' ? 1 : 0),
    )
    return { ...solid, filled: unpackFilled(filled, solid.positions.length / 3) }
  }

  /** Copy of the body with few triangles, still closed and valid; throws when there is none. */
  solidDocument(maxTriangles = PHOTO_DOCUMENT_TRIANGLES): PhotoSurface {
    return this.response<PhotoSurface>(this.wasm.photo_solid_compact(maxTriangles))
  }

  /** The photos baked onto the body, or onto the dense surface without one. */
  texture(maxSide = PHOTO_ATLAS_SIDE): PhotoTexture {
    const { ptr, len, ...texture } = this.response<{
      ptr: number
      len: number
      source: 'solid' | 'dense'
      width: number
      height: number
      report: PhotoAtlasReport
    }>(this.wasm.photo_atlas(maxSide))
    return { ...texture, glb: this.takePayload({ ptr, len }) }
  }

  /** Copies parts one after another into a new kernel buffer, which the next call consumes. */
  private upload(parts: Uint8Array[], allocate: (size: number) => number): [pointer: number, size: number] {
    const size = parts.reduce((sum, part) => sum + part.length, 0)
    const pointer = allocate(size)
    if (!pointer) throw new Error('The data is too large for the photo kernel')
    let offset = pointer
    for (const part of parts) {
      new Uint8Array(this.wasm.memory.buffer, offset, part.length).set(part)
      offset += part.length
    }
    return [pointer, size]
  }

  /** Distances between two meshes, after a fit if wanted. Needs no photos. */
  compare(surface: PhotoMesh, reference: PhotoMesh, options: PhotoCompareOptions): PhotoComparison {
    const packet = encodeBinary({
      ...options,
      surfaceVertices: surface.positions.length / 3,
      referenceVertices: reference.positions.length / 3,
    })
    const sent: [number, number][] = []
    try {
      for (const mesh of [surface, reference]) {
        sent.push(this.upload(photoMeshBytes(mesh), size => this.wasm.photo_mesh_alloc(size)))
      }
      sent.push(this.upload([packet], size => this.wasm.photo_alloc(size)))
    } catch (error) {
      for (const [pointer, size] of sent) this.wasm.photo_free(pointer, size)
      throw error
    }
    const [a, b, c] = sent as [[number, number], [number, number], [number, number]]
    return this.response<PhotoComparison>(this.wasm.photo_compare(...a, ...b, ...c))
  }

  /** Scale from measured lengths between marked points. Needs no photos. */
  scale(distances: readonly PhotoKnownDistance[]): PhotoScaleEstimate {
    const sent = this.upload([encodeBinary(distances)], size => this.wasm.photo_alloc(size))
    return this.response<PhotoScaleEstimate>(this.wasm.photo_scale(...sent))
  }

  clear(): void {
    this.response(this.wasm.photo_run(0, 0))
  }
}
