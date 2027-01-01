import type { PhotoMesh, PhotoScaleEstimate } from './measure'

export type PhotoPoint = readonly [number, number, number]
type Positions = ArrayLike<number>

/**
 * Positive length typed by hand, with a decimal comma or point and spaces between groups of
 * three digits. English text also has commas between groups, so there "1,234" may mean two
 * lengths and is refused like anything else that is not clear.
 */
export function parseMillimetres(text: string, english = false): number | null {
  let plain = text.trim().replace(/[\u00a0\u202f]/g, ' ')
  if (/^\d{1,3}( \d{3})+([.,]\d*)?$/.test(plain)) plain = plain.replaceAll(' ', '')
  if (english) {
    if (ambiguousMillimetres(plain)) return null
    if (/^\d{1,3}(,\d{3})+\.\d*$/.test(plain) || /^\d{1,3}(,\d{3}){2,}$/.test(plain)) plain = plain.replaceAll(',', '')
  }
  plain = plain.replace(',', '.')
  if (!/^(\d+\.?\d*|\.\d+)$/.test(plain)) return null
  const value = Number(plain)
  return Number.isFinite(value) && value > 0 ? value : null
}

/** In English text: a thousand and more, or a decimal comma. */
export function ambiguousMillimetres(text: string): boolean {
  return /^[1-9]\d{0,2},\d{3}$/.test(text.trim())
}

/** Full size along the axes of the model. */
export function photoExtent(positions: Positions): [number, number, number] {
  const low = [Infinity, Infinity, Infinity]
  const high = [-Infinity, -Infinity, -Infinity]
  for (let i = 0; i < positions.length; i++) {
    low[i % 3] = Math.min(low[i % 3]!, positions[i]!)
    high[i % 3] = Math.max(high[i % 3]!, positions[i]!)
  }
  return [0, 1, 2].map(axis => (positions.length ? high[axis]! - low[axis]! : 0)) as [number, number, number]
}

/** Millimetres per unit from one known length, or null when it cannot be told. */
export function scaleFromLength(length: number, millimetres: number | null): number | null {
  const scale = millimetres === null ? NaN : millimetres / length
  return Number.isFinite(scale) && scale > 0 ? scale : null
}

export function scaledPhotoMesh(
  mesh: { positions: Positions; triangles: ArrayLike<number> },
  scale: number,
): PhotoMesh {
  return {
    positions: Float64Array.from(mesh.positions, value => value * scale),
    triangles: Uint32Array.from(mesh.triangles),
  }
}

export type PhotoSizeMethod = 'distances' | 'width' | 'height'

/** How the size was found, for the report. */
export interface PhotoSizeRecord {
  method: PhotoSizeMethod
  millimetresPerUnit: number
  /** Known length of the longest side on the table, or along X without a table. */
  widthMm?: number
  /** Known height over the table. */
  heightMm?: number
  distances?: { from: PhotoPoint; to: PhotoPoint; millimetres: number }[]
  estimate?: PhotoScaleEstimate
}
