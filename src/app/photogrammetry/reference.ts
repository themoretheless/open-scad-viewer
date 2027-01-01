import { parseOpenScadStl } from '../../exchange/openScadImport'
import { triangleDegenerate } from '../../exchange/openScadImport/parseOpenScadStl'
import { photoExtent } from './size'
import type { PhotoMesh } from './measure'

/** Holds 1.3 million triangles of a binary STL, which the comparison can take. */
export const MAX_REFERENCE_BYTES = 64 * 1024 * 1024

/** STL has no unit, so the user names it. */
export const REFERENCE_UNITS = { mm: 1, cm: 10, in: 25.4, m: 1000 } as const
export type PhotoReferenceUnit = keyof typeof REFERENCE_UNITS
/** A smaller part, in millimetres, is more likely a file in other units. */
export const DOUBTFUL_REFERENCE_SIDE = 10

export interface PhotoReference {
  name: string
  mesh: PhotoMesh
  /** Full size along X, Y and Z in units of the file. */
  size: [number, number, number]
}

/** The reader of the document stops at 250,000 triangles; a reference is only measured. */
function binaryStl(data: Uint8Array): PhotoMesh | null {
  const view = new DataView(data.buffer, data.byteOffset, data.byteLength)
  if (data.length < 84 || 84 + view.getUint32(80, true) * 50 !== data.length) return null
  const count = view.getUint32(80, true)
  const positions = new Float32Array(count * 9)
  const triangles = new Uint32Array(count * 3)
  let corners = 0
  for (let t = 0; t < count; t++) {
    for (let k = 0; k < 9; k++) {
      const value = view.getFloat32(84 + t * 50 + 12 + k * 4, true)
      if (!Number.isFinite(value)) throw new Error(`STL triangle ${t + 1} contains a non-finite coordinate.`)
      positions[corners * 3 + k] = value
    }
    if (triangleDegenerate(positions, corners, corners + 1, corners + 2)) continue
    for (let end = corners + 3; corners < end; corners++) triangles[corners] = corners
  }
  if (!corners) throw new Error('STL contains no non-degenerate triangles.')
  return { positions: positions.slice(0, corners * 3), triangles: triangles.slice(0, corners) }
}

/** Reference mesh from a binary or text STL. */
export async function readPhotoReference(file: File): Promise<PhotoReference> {
  if (file.size > MAX_REFERENCE_BYTES) throw new Error('The STL file exceeds 64 MiB')
  const data = new Uint8Array(await file.arrayBuffer())
  let mesh = binaryStl(data)
  if (!mesh) {
    const geometry = parseOpenScadStl({ path: file.name, kind: 'blob', data, byteLength: data.length, sha256: '' })
    mesh = { positions: geometry.vertices, triangles: geometry.triangles }
  }
  return { name: file.name, mesh, size: photoExtent(mesh.positions) }
}
