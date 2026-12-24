/** Surface looks of a Solid body: procedural patterns, a picture, and the environment around the scene. */
export const SOLID_PATTERNS = ['wood', 'brushed', 'carbon', 'knurl', 'layers', 'checker', 'image'] as const
export type SolidPattern = (typeof SOLID_PATTERNS)[number]
export interface SolidTexture {
  pattern: SolidPattern
  /** Size of one repeat, mm. */
  sizeMm: number
  /** Turn about the vertical axis, degrees. */
  angleDeg?: number
  /** The picture itself for `image`, so a project file needs nothing beside it. */
  image?: string
}
export const SOLID_TEXTURE_PIXELS = 512
export const SOLID_TEXTURE_LAYERS = 16
/** Characters of the stored picture; a 512 px photograph takes about a third of this. */
export const SOLID_IMAGE_LIMIT = 400_000
const IMAGE = /^data:image\/(?:png|jpeg|webp);base64,[A-Za-z0-9+/]+=*$/

export function validSolidTexture(value: unknown): value is SolidTexture {
  if (!value || typeof value !== 'object') return false
  const { pattern, sizeMm, angleDeg = 0, image } = value as SolidTexture
  return (
    SOLID_PATTERNS.includes(pattern) &&
    typeof sizeMm === 'number' &&
    sizeMm >= 0.01 &&
    sizeMm <= 10_000 &&
    typeof angleDeg === 'number' &&
    Math.abs(angleDeg) <= 360 &&
    (pattern === 'image'
      ? typeof image === 'string' && image.length <= SOLID_IMAGE_LIMIT && IMAGE.test(image)
      : image === undefined)
  )
}

/** Reads a chosen picture and shrinks it to the size the display uses. */
export async function readSolidImage(file: Blob): Promise<string> {
  const bitmap = await createImageBitmap(file)
  try {
    const canvas = document.createElement('canvas')
    canvas.width = canvas.height = SOLID_TEXTURE_PIXELS
    canvas.getContext('2d')!.drawImage(bitmap, 0, 0, SOLID_TEXTURE_PIXELS, SOLID_TEXTURE_PIXELS)
    for (const quality of [0.9, 0.75, 0.5]) {
      const image = canvas.toDataURL('image/jpeg', quality)
      if (image.length <= SOLID_IMAGE_LIMIT) return image
    }
    throw Error('The picture is too large to store in the project.')
  } finally {
    bitmap.close()
  }
}
