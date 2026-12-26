import { runGpuMatching } from '../app/photogrammetry/gpuMatching'
import { runGpuSweep } from '../app/photogrammetry/gpuSweep'
import {
  PhotogrammetryKernel,
  type PhotoDensePreset,
  type PhotoDiagnostics,
  type PhotoReconstruction,
  type PhotoSurface,
} from '../app/photogrammetry/kernel'
import type { PhotoTimings, PhotoWorkerEvent, PhotoWorkerRequest } from '../app/photogrammetry/workerProtocol'
import { activeGpuMemoryArchitecture } from '../render/webgpuCompute'

const scope = self as unknown as { postMessage: (event: PhotoWorkerEvent, transfer: Transferable[]) => void }
const post = (event: PhotoWorkerEvent, transfer: Transferable[] = []) => scope.postMessage(event, transfer)
const errorMessage = (error: unknown) => (error instanceof Error ? error.message : String(error))

function pushSurfaceBuffers(
  buffers: Transferable[],
  surface: PhotoSurface['documentSurface'] | PhotoSurface | undefined,
): void {
  if (!surface) return
  if (ArrayBuffer.isView(surface.positions)) buffers.push(surface.positions.buffer as ArrayBuffer)
  if (ArrayBuffer.isView(surface.colors)) buffers.push(surface.colors.buffer as ArrayBuffer)
  if (ArrayBuffer.isView(surface.triangles)) buffers.push(surface.triangles.buffer as ArrayBuffer)
}

/** Geometry buffers move to the main thread by transfer; a structured clone would copy them again. */
function transferList(result: PhotoSurface): Transferable[] {
  const buffers: Transferable[] = []
  pushSurfaceBuffers(buffers, result)
  pushSurfaceBuffers(buffers, result.documentSurface)
  return buffers
}

/** Compaction is an optional CAD export; its failure must preserve the full surface. */
function publishSurface(kernel: PhotogrammetryKernel, result: PhotoSurface): void {
  try {
    result.documentSurface = kernel.compact()
  } catch (error) {
    post({ type: 'warning', message: errorMessage(error) })
  }
  post({ type: 'surface', result }, transferList(result))
}

function reconstructSurface(kernel: PhotogrammetryKernel, resolution: number, preset?: PhotoDensePreset): void {
  try {
    publishSurface(kernel, preset === undefined ? kernel.dense(resolution) : kernel.dense(resolution, preset))
  } catch (error) {
    post({ type: 'warning', message: errorMessage(error) })
  }
}

/** Dense via the browser WebGPU sweep; any failure falls back to the CPU path. */
async function reconstructSurfaceGpu(
  kernel: PhotogrammetryKernel,
  resolution: number,
  preset: PhotoDensePreset | undefined,
  timings: PhotoTimings,
): Promise<boolean> {
  const prepareStart = performance.now()
  const prepared = preset === undefined ? kernel.densePrepare(resolution) : kernel.densePrepare(resolution, preset)
  timings.densePrepareMs = performance.now() - prepareStart
  if (!prepared) return false
  const sweepStart = performance.now()
  const scores = await runGpuSweep(prepared.payload, prepared.wgsl, prepared.wgslVariants)
  timings.denseSweepMs = performance.now() - sweepStart
  const finishStart = performance.now()
  const result = kernel.denseFinish(scores)
  timings.denseFinishMs = performance.now() - finishStart
  publishSurface(kernel, result)
  return true
}

/** Sparse matching via the browser WebGPU; any failure falls back to the CPU path. */
async function reconstructSparseGpu(
  kernel: PhotogrammetryKernel,
  timings: PhotoTimings,
): Promise<PhotoReconstruction | null> {
  const prepareStart = performance.now()
  const prepared = kernel.sparsePrepare()
  timings.sparsePrepareMs = performance.now() - prepareStart
  if (!prepared) return null
  const matchStart = performance.now()
  const matched = await runGpuMatching(prepared.payload, prepared.wgsl)
  timings.sparseMatchMs = performance.now() - matchStart
  const finishStart = performance.now()
  const reconstruction = kernel.sparseFinish(matched)
  timings.sparseFinishMs = performance.now() - finishStart
  return reconstruction
}

// Returns the promise so tests (and careful hosts) can await the async GPU stretch.
self.onmessage = (event: MessageEvent<PhotoWorkerRequest>) => run(event.data)

// The CPU path contains no awaits, so it still runs fully synchronously; the
// WebGPU branch is the only asynchronous stretch.
async function run(data: PhotoWorkerRequest): Promise<void> {
  let kernel: PhotogrammetryKernel | undefined
  const timings: PhotoTimings = { sparseMs: 0, denseMs: 0 }
  try {
    kernel = new PhotogrammetryKernel(data.module)
    if (data.images.some(image => image.calibration)) post({ type: 'stage', stage: 'calibration' })
    const calibrationStart = performance.now()
    for (const image of data.images) kernel.add(image)
    timings.preparationMs = performance.now() - calibrationStart
    if (data.chessboard) {
      post({ type: 'chessboard', lens: kernel.chessboard(data.chessboard.columns, data.chessboard.rows) })
      post({ type: 'done', timings })
      return
    }

    post({ type: 'stage', stage: 'cameras' })
    const sparseStart = performance.now()
    let sparse: PhotoReconstruction
    if (data.gpu) {
      const gpu = await reconstructSparseGpu(kernel, timings).catch(error => {
        post({ type: 'warning', message: `WebGPU matching unavailable: ${errorMessage(error)}` })
        return null
      })
      if (gpu) {
        timings.sparsePath = 'gpu'
        const memArch = activeGpuMemoryArchitecture()
        if (memArch) timings.gpuMemoryArchitecture = memArch
        sparse = gpu
      } else {
        timings.sparsePath = 'cpu'
        sparse = kernel.sparse()
      }
    } else {
      timings.sparsePath = 'cpu'
      sparse = kernel.sparse()
    }
    timings.sparseMs = performance.now() - sparseStart
    post({ type: 'sparse', result: sparse }, transferList(sparse))

    if (data.dense) {
      post({ type: 'stage', stage: 'depth' })
      const denseStart = performance.now()
      const gpuEligible =
        data.densePreset === undefined || data.densePreset === 'baseline' || data.densePreset === 'accurate'
      const gpu =
        data.gpu && gpuEligible
          ? await reconstructSurfaceGpu(kernel, data.resolution, data.densePreset, timings).catch(error => {
              post({ type: 'warning', message: `WebGPU sweep unavailable: ${errorMessage(error)}` })
              return false
            })
          : false
      if (gpu) {
        timings.densePath = 'gpu'
        if (!timings.gpuMemoryArchitecture) {
          const memArch = activeGpuMemoryArchitecture()
          if (memArch) timings.gpuMemoryArchitecture = memArch
        }
      } else {
        timings.densePath = 'cpu'
        reconstructSurface(kernel, data.resolution, data.densePreset)
      }
      timings.denseMs = performance.now() - denseStart
    }
    post({ type: 'done', timings })
  } catch (error) {
    let diagnostics: PhotoDiagnostics | undefined
    try {
      diagnostics = kernel?.report() ?? undefined
    } catch {
      // Preserve the original error if report transport also fails.
    }
    post({ type: 'error', message: errorMessage(error), ...(diagnostics !== undefined ? { diagnostics } : {}) })
  } finally {
    try {
      kernel?.clear()
    } catch {
      // The UI terminates this disposable Worker; cleanup cannot replace its outcome.
    }
  }
}
