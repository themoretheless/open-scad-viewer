import type { PhotoSurface } from './kernel'

/** 'estimate' finds the plane the object stood on, such as a table, and makes it the underside. */
export type PhotoSolidBase = 'none' | 'estimate'

/** What closing did. Lengths, areas and volumes are in units of the reconstruction. */
export interface PhotoSolidReport {
  spacing: number
  grid: number[]
  area: number
  /** Share of the area that no photo showed and that was filled in. */
  filledShare: number
  volume: number
  /** Largest first. */
  bodyVolumes: number[]
  bodiesDropped: number
  droppedVolume: number
  /** Volume of closed hollows that were made solid. */
  hollowsFilled: number
  /** Plane used as the underside: points p with dot(normal, p) = offset. */
  base: { normal: number[]; offset: number } | null
  supportLayer: number
  trianglesIgnored: number
  straysIgnored: number
  camerasUsed: number
  /** Cameras that ended up inside the body, which cannot be right. */
  camerasInside: number
  /** Share of the volume missing only because cameras saw through it; a large one is a reason to doubt. */
  carvedShare: number
  emptyInsideShare: number
  /** Distance of the observed surface to the body. */
  inputDistanceMean: number
  inputDistanceP95: number
}

/** Closed, outward oriented body. `documentSurface` is its small copy for the CAD document. */
export interface PhotoSolid extends PhotoSurface {
  /** Per vertex: 1 where no photo showed the surface. */
  filled: Uint8Array
  report: PhotoSolidReport
}

export interface PhotoAtlasReport {
  /** Texels per photo pixel; 1 is the full detail of the photos. */
  scale: number
  lowestScale: number
  charts: number
  occupancy: number
  /** Share of the area that no photo shows. */
  unseenAreaShare: number
  flatAreaShare: number
  borrowedTexelShare: number
  /** Brightness factor of every photo, per channel. */
  gains: number[][]
  seamStepBefore: number | null
  seamStepAfter: number | null
}

export interface PhotoTexture {
  /** Binary glTF file with the texture inside. */
  glb: Uint8Array<ArrayBuffer>
  /** The surface that was textured. */
  source: 'solid' | 'dense'
  width: number
  height: number
  report: PhotoAtlasReport
}

export const PHOTO_SOLID_CELLS = 128
export const PHOTO_ATLAS_SIDE = 2048
/** Most triangles of the copy for the CAD document: at most 7.5 of the 25,000 syntax nodes each. */
export const PHOTO_DOCUMENT_TRIANGLES = 3000
/** Fewest triangles the kernel reduces a body to. */
export const MIN_PHOTO_DOCUMENT_TRIANGLES = 100
// Longest text of a triangle: one face and half a point in photoScadSource.
const CHARACTERS_PER_TRIANGLE = 38

/** Triangles of a closed body whose text surely fits into this much of the document. */
export function photoDocumentTriangles(sourceBudget: number): number {
  const fitting = Math.floor((sourceBudget - 200) / CHARACTERS_PER_TRIANGLE)
  return Math.max(MIN_PHOTO_DOCUMENT_TRIANGLES, Math.min(PHOTO_DOCUMENT_TRIANGLES, fitting || 0))
}

/** One bit per vertex, lowest first, as one byte per vertex. */
export function unpackFilled(words: readonly number[], vertices: number): Uint8Array {
  const filled = new Uint8Array(vertices)
  for (let i = 0; i < vertices; i++) filled[i] = (words[i >> 5]! >>> (i & 31)) & 1
  return filled
}
