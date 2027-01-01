import type {
  PhotoChessboardLens,
  PhotoDensePreset,
  PhotoDiagnostics,
  PhotoPixels,
  PhotoReconstruction,
  PhotoSurface,
} from './kernel'
import type { PhotoCompareOptions, PhotoComparison, PhotoKnownDistance, PhotoMesh, PhotoScaleEstimate } from './measure'
import type { PhotoSolid, PhotoSolidBase, PhotoTexture } from './solid'
import type { WebGpuMemoryArchitecture } from '../../render/webgpuFeatures'

export interface PhotoWorkerRequest {
  /** Kernel module compiled once on the main thread; the Worker only instantiates it. */
  module: WebAssembly.Module
  /** Try the WebGPU depth sweep first (baseline dense preset only); the CPU path
   * remains the fallback and the reference. */
  gpu?: boolean
  images: PhotoPixels[]
  /** The photos show a printed board: find the lens instead of a model. */
  chessboard?: { columns: number; rows: number }
  dense: boolean
  resolution: number
  densePreset?: PhotoDensePreset
  /** Close the dense surface into a solid body. */
  solid?: {
    base: PhotoSolidBase
    /** Grid cells along the longest side, 24 to 160. */
    cells?: number
    /** Most triangles of the copy for the CAD document; see photoDocumentTriangles. */
    documentTriangles?: number
  }
  /** Bake the photos onto the body, or onto the dense surface without one. */
  texture?: {
    /** Largest side of the texture, a power of two from 64 to 4096. */
    maxSide?: number
  }
}

/** Measurements that need no photos. They answer with one result and 'done', or with 'error'. */
export interface PhotoCompareRequest {
  module: WebAssembly.Module
  measure: 'compare'
  surface: PhotoMesh
  /** Triangles of `surface` to measure alone, in the place where the whole fits. */
  part?: Uint32Array
  reference: PhotoMesh
  options: PhotoCompareOptions
}
export interface PhotoScaleRequest {
  module: WebAssembly.Module
  measure: 'scale'
  distances: readonly PhotoKnownDistance[]
}
export type PhotoMeasureRequest = PhotoCompareRequest | PhotoScaleRequest

export interface PhotoTimings {
  preparationMs?: number
  sparseMs: number
  /** Which matcher produced the cameras: browser WebGPU round trip or host CPU. */
  sparsePath?: 'gpu' | 'cpu'
  /** Active GPU memory architecture when a WebGPU stage executed ('uma' vs 'duma'). */
  gpuMemoryArchitecture?: WebGpuMemoryArchitecture
  /** Browser GPU matching stage breakdown (present when sparsePath is 'gpu'). */
  sparsePrepareMs?: number
  sparseMatchMs?: number
  sparseFinishMs?: number
  denseMs: number
  /** Which estimator path produced the dense surface: browser WebGPU sweep or host CPU. */
  densePath?: 'gpu' | 'cpu'
  /** Browser GPU dense sweep stage breakdown (present when densePath is 'gpu'). */
  densePrepareMs?: number
  denseSweepMs?: number
  denseFinishMs?: number
  /** Closing with the copy for the document, and baking; present when asked for. */
  solidMs?: number
  textureMs?: number
  /** Present for a measurement. */
  measureMs?: number
}

export type PhotoWorkerEvent =
  | { type: 'stage'; stage: 'calibration' | 'cameras' | 'depth' | 'solid' | 'texture' | 'compare' | 'scale' }
  | { type: 'sparse'; result: PhotoReconstruction }
  | { type: 'surface'; result: PhotoSurface }
  | { type: 'chessboard'; lens: PhotoChessboardLens }
  | { type: 'solid'; result: PhotoSolid }
  | { type: 'texture'; result: PhotoTexture }
  | { type: 'comparison'; result: PhotoComparison }
  | { type: 'scale'; result: PhotoScaleEstimate }
  /** `stage` names an optional step that failed; earlier results stay valid. */
  | { type: 'warning'; message: string; stage?: 'solid' | 'document' | 'texture' }
  | { type: 'error'; message: string; diagnostics?: PhotoDiagnostics }
  | { type: 'done'; timings: PhotoTimings }
