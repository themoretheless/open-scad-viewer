import type { PhotoCalibrationDocument, PhotoCalibrationGroup } from './calibration'
import type { PhotoChessboardLens } from './kernel'

/** Photos of the board are read larger than photos of the subject: the lens is measured once. */
export const CHESSBOARD_PHOTO_SIDE = 1600

/** Inner corners of a printed board: 3 to 32 each way. */
export const validChessboard = (columns: number, rows: number): boolean =>
  [columns, rows].every(n => Number.isInteger(n) && n >= 3 && n <= 32)

/** The measured lens in pixels of the original photos, as the calibration file states it. */
export function chessboardGroup(
  lens: PhotoChessboardLens,
  original: { width: number; height: number },
  board: { columns: number; rows: number },
  measuredAt: string,
): PhotoCalibrationGroup {
  const x = original.width / lens.width,
    y = original.height / lens.height,
    used = lens.photoRms.filter(rms => rms !== null).length
  return {
    id: `chessboard-${original.width}x${original.height}`,
    label: `Chessboard ${board.columns}×${board.rows}, ${original.width}×${original.height}`,
    source: `${used} of ${lens.photoRms.length} photos, corner error ${lens.rms.toFixed(3)} px at ${lens.width}×${lens.height}`,
    measuredAt,
    imageWidth: original.width,
    imageHeight: original.height,
    fx: lens.fx * x,
    fy: lens.fy * y,
    // Pixel centres are integers in both rasters.
    cx: (lens.cx + 0.5) * x - 0.5,
    cy: (lens.cy + 0.5) * y - 0.5,
    distortion: { model: 'brown-conrady', k1: lens.k1, k2: lens.k2, k3: lens.k3, p1: lens.p1, p2: lens.p2 },
  }
}

/** Adds a measured group, replacing the one with its id. */
export function withCalibrationGroup(
  document: PhotoCalibrationDocument | null,
  group: PhotoCalibrationGroup,
): PhotoCalibrationDocument {
  const groups = (document?.groups ?? []).filter(other => other.id !== group.id)
  return {
    format: 'open-scad-viewer/photo-calibration',
    version: 1,
    coordinateSystem: 'oriented-pixel-centers',
    groups: [...groups, group],
  }
}
