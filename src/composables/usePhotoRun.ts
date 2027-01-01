import { computed, ref, shallowRef } from 'svet'
import type { PhotoCalibrationGroup } from '../app/photogrammetry/calibration'
import { decodePhoto, type ImportedPhoto } from '../app/photogrammetry/input'
import type { PhotoDiagnostics, PhotoPixels, PhotoReconstruction, PhotoSurface } from '../app/photogrammetry/kernel'
import { photoWarning } from '../app/photogrammetry/messages'
import { compilePhotogrammetryKernel } from '../app/photogrammetry/module'
import type { PhotoComparisonRecord, PhotoReportInput, PhotoRunReport } from '../app/photogrammetry/report'
import type { PhotoSolid, PhotoTexture } from '../app/photogrammetry/solid'
import type { PhotoTimings, PhotoWorkerEvent, PhotoWorkerRequest } from '../app/photogrammetry/workerProtocol'
import type { PhotoJob, PhotoJobState } from './usePhotoJob'

export type PhotoRunSettings = PhotoRunReport['settings']
const DECODE_LANES = 4

/** A reconstruction and its results, which stay until the next one has something to show. */
export function usePhotoRun(job: PhotoJobState, resetSize: () => void) {
  const sparse = shallowRef<PhotoReconstruction | null>(null)
  const surface = shallowRef<PhotoSurface | null>(null)
  const solid = shallowRef<PhotoSolid | null>(null)
  const texture = shallowRef<PhotoTexture | null>(null)
  const comparison = shallowRef<PhotoComparisonRecord | null>(null)
  const failure = shallowRef<PhotoDiagnostics | null>(null)
  const timings = shallowRef<PhotoTimings | null>(null)
  const inputs = shallowRef<readonly PhotoReportInput[]>([])
  const settings = shallowRef<PhotoRunSettings>({ dense: true, resolution: 128, maxImageSide: 960 })
  /** The shown results are from an earlier run than the last one. */
  const outdated = ref(false)
  const diagnostics = computed(() => sparse.value?.diagnostics ?? failure.value)

  function clearResults() {
    sparse.value = null
    surface.value = null
    solid.value = null
    texture.value = null
    comparison.value = null
    failure.value = null
    timings.value = null
    inputs.value = []
    outdated.value = false
  }
  /** For other photos or another lens: marked points and the size go as well. */
  function clear() {
    clearResults()
    job.clearNotes()
    resetSize()
  }

  async function decode(
    photos: readonly ImportedPhoto[],
    calibrations: readonly (PhotoCalibrationGroup | undefined)[],
    side: number,
    current: PhotoJob,
  ): Promise<PhotoPixels[] | null> {
    const images: PhotoPixels[] = new Array(photos.length)
    let next = 0
    const lane = async () => {
      while (next < photos.length) {
        const image = next++
        const photo = photos[image]!
        images[image] = await decodePhoto(photo.file, photo.equivalent, side, current.signal, calibrations[image])
        if (!current.active()) return
      }
    }
    await Promise.all(Array.from({ length: Math.min(DECODE_LANES, photos.length) }, lane))
    return current.active() ? images : null
  }

  async function run(
    photos: readonly ImportedPhoto[],
    calibrations: readonly (PhotoCalibrationGroup | undefined)[],
    chosen: PhotoRunSettings,
    steps: Pick<PhotoWorkerRequest, 'solid' | 'texture' | 'densePreset'>,
  ) {
    const current = job.begin('decode')
    outdated.value = sparse.value !== null
    let used: readonly PhotoReportInput[] = []
    /** From here on the new results are shown instead of the old ones. */
    const commit = (cameras: string | null) => {
      const same = cameras !== null && cameras === JSON.stringify(sparse.value?.cameras)
      clearResults()
      settings.value = chosen
      inputs.value = used
      if (!same) resetSize()
    }
    const receive = (event: PhotoWorkerEvent) => {
      if (event.type === 'stage') job.stage.value = event.stage
      if (event.type === 'sparse') {
        // The same cameras mean the same coordinates, so marked points stay where they were.
        commit(JSON.stringify(event.result.cameras))
        sparse.value = event.result
      }
      if (event.type === 'surface') surface.value = event.result
      if (event.type === 'solid') solid.value = event.result
      if (event.type === 'texture') texture.value = event.result
      if (event.type === 'warning') job.warn(ru => photoWarning(event, ru))
      if (event.type === 'done') timings.value = event.timings
      if (event.type === 'error' && !sparse.value) {
        commit(null)
        failure.value = event.diagnostics ?? null
      }
    }
    try {
      // Compilation overlaps decoding; the compiled module is cloned into the disposable Worker.
      const compiling = compilePhotogrammetryKernel()
      const images = await decode(photos, calibrations, chosen.maxImageSide, current)
      if (!images) return
      used = images.map(({ width, height, focal, calibration }, image) => {
        const { file, equivalent } = photos[image]!
        const entry = { image, name: file.name, bytes: file.size, equivalent, width, height, focalPixels: focal }
        return calibration ? { ...entry, calibration } : entry
      })
      const module = await compiling
      if (!current.active()) return
      const { dense, resolution } = chosen
      job.launch(current, { module, images, dense, resolution, gpu: true, ...steps }, receive)
    } catch (error) {
      job.failWith(current, error)
    }
  }
  return { sparse, surface, solid, texture, comparison, timings, inputs, settings, diagnostics, outdated, clear, run }
}
