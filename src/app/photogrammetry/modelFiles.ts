import type { MeshData } from '../../core/mesh'
import { buildBinaryStl } from '../../exchange/meshExport'
import type { PhotoSurface } from './kernel'

const IDENTITY = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1]
const JSON_CHUNK = 0x4e4f534a

/** Closed body as binary STL. The format has no unit; the numbers are millimetres. */
export function photoStl(solid: Pick<PhotoSurface, 'positions' | 'triangles'>, millimetresPerUnit: number): Uint8Array {
  if (!Number.isFinite(millimetresPerUnit) || millimetresPerUnit <= 0) throw new Error('The size is not known')
  const count = solid.positions.length / 3
  const vertices = new Float32Array(count * 6)
  for (let i = 0; i < count; i++) {
    for (let axis = 0; axis < 3; axis++) {
      vertices[i * 6 + axis] = solid.positions[i * 3 + axis]! * millimetresPerUnit
    }
  }
  const mesh = {
    vertices,
    indices: Uint32Array.from(solid.triangles),
    transform: new Float32Array(IDENTITY),
  } as unknown as MeshData
  return buildBinaryStl([mesh], 'Photo model')
}

/** Lengths in glTF are metres, so the root node gets the size. Everything else stays as it was. */
export function photoGlb(glb: Uint8Array, millimetresPerUnit: number): Uint8Array<ArrayBuffer> {
  if (!Number.isFinite(millimetresPerUnit) || millimetresPerUnit <= 0) throw new Error('The size is not known')
  const view = new DataView(glb.buffer, glb.byteOffset, glb.byteLength)
  const length = view.getUint32(12, true)
  if (view.getUint32(16, true) !== JSON_CHUNK) throw new Error('Invalid GLB')
  const rest = glb.subarray(20 + length)
  const json = JSON.parse(new TextDecoder().decode(glb.subarray(20, 20 + length)))
  const factor = millimetresPerUnit / 1000
  const node = json.nodes[0]
  node.scale = [factor, factor, factor]
  node.translation = (node.translation ?? [0, 0, 0]).map((value: number) => value * factor)
  let text = JSON.stringify(json)
  const bytes = new TextEncoder().encode(text)
  text += ' '.repeat((4 - (bytes.length % 4)) % 4)
  const head = new TextEncoder().encode(text)
  const result = new Uint8Array(20 + head.length + rest.length)
  result.set(glb.subarray(0, 20))
  result.set(head, 20)
  result.set(rest, 20 + head.length)
  const out = new DataView(result.buffer)
  out.setUint32(8, result.length, true)
  out.setUint32(12, head.length, true)
  return result
}
