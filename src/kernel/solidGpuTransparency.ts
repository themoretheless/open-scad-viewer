import { SOLID_VERTEX_FLOATS } from './solidGpuPipeline'
import { TransparentBsp, type TransparentFragment } from '../render/transparentBsp'

export function buildSolidTransparentBsp(options: {
  device: GPUDevice | null
  packed: Float32Array | null
  transparentTriangles: ReadonlyArray<{ first: number; body: string }>
  dragOffsets: ReadonlyMap<string, readonly [number, number, number]>
  ranges: ReadonlyMap<string, { start: number; count: number }>
  vertexBuffer: GPUBuffer | null
  onTransparencyLimit?: ((limited: boolean) => void) | undefined
  onPromotedOpaque: (addedCount: number) => void
}): {
  tree: TransparentBsp | null
  order: Uint32Array | null
  buffer: GPUBuffer | null
  indexes: GPUBuffer | null
} {
  const { device, packed, transparentTriangles, dragOffsets, ranges, vertexBuffer } = options
  if (!device || !packed || !transparentTriangles.length) {
    return { tree: null, order: null, buffer: null, indexes: null }
  }
  const fragments: TransparentFragment[] = new Array(transparentTriangles.length)
  for (let ti = 0; ti < transparentTriangles.length; ti++) {
    const t = transparentTriangles[ti]!
    const delta = dragOffsets.get(t.body)
    const dx = delta ? delta[0] : 0,
      dy = delta ? delta[1] : 0,
      dz = delta ? delta[2] : 0
    const v0 = new Array<number>(SOLID_VERTEX_FLOATS),
      v1 = new Array<number>(SOLID_VERTEX_FLOATS),
      v2 = new Array<number>(SOLID_VERTEX_FLOATS)
    const b0 = t.first * SOLID_VERTEX_FLOATS,
      b1 = b0 + SOLID_VERTEX_FLOATS,
      b2 = b1 + SOLID_VERTEX_FLOATS
    v0[0] = packed[b0]! + dx
    v0[1] = packed[b0 + 1]! + dy
    v0[2] = packed[b0 + 2]! + dz
    v1[0] = packed[b1]! + dx
    v1[1] = packed[b1 + 1]! + dy
    v1[2] = packed[b1 + 2]! + dz
    v2[0] = packed[b2]! + dx
    v2[1] = packed[b2 + 1]! + dy
    v2[2] = packed[b2 + 2]! + dz
    for (let k = 3; k < SOLID_VERTEX_FLOATS; k++) {
      v0[k] = packed[b0 + k]!
      v1[k] = packed[b1 + k]!
      v2[k] = packed[b2 + k]!
    }
    fragments[ti] = { owner: t.body, triangle: [v0, v1, v2] as unknown as TransparentFragment['triangle'] }
  }
  let tree: TransparentBsp
  try {
    tree = new TransparentBsp(fragments)
  } catch (error) {
    if (
      !(error instanceof Error) ||
      !/^Transparency (?:(?:input|operation|fragment) limit exceeded|(?:input|output) exceeds transport limit)$/.test(
        error.message,
      )
    )
      throw error
    options.onTransparencyLimit?.(true)
    for (const triangle of transparentTriangles)
      for (let i = 0; i < 3; i++) packed[(triangle.first + i) * SOLID_VERTEX_FLOATS + 12] = 1
    options.onPromotedOpaque(transparentTriangles.length * 3)
    if (vertexBuffer) {
      const display = new Float32Array(packed)
      for (const [id, delta] of dragOffsets) {
        const range = ranges.get(id)!
        for (let i = 0; i < range.count; i++)
          for (let k = 0; k < 3; k++) {
            const j = (range.start + i) * SOLID_VERTEX_FLOATS + k
            display[j] = display[j]! + delta[k]!
          }
      }
      device.queue.writeBuffer(vertexBuffer, 0, display)
    }
    return { tree: null, order: null, buffer: null, indexes: null }
  }
  if (!tree.fragmentCount) return { tree, order: null, buffer: null, indexes: null }
  // The corners go to the GPU once. A turn of the camera sends only the order of the triangles.
  const data = Float32Array.from(tree.vertices)
  const buffer = device.createBuffer({
    size: data.byteLength,
    usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST,
  })
  device.queue.writeBuffer(buffer, 0, data)
  const order = new Uint32Array(tree.fragmentCount)
  const indexes = device.createBuffer({
    size: order.length * 3 * 4,
    usage: GPUBufferUsage.INDEX | GPUBufferUsage.COPY_DST,
  })
  return { tree, order, buffer, indexes }
}

/** Numbers of the corners from the farthest triangle to the nearest. */
export function transparentIndexes(
  tree: TransparentBsp,
  towardEye: readonly [number, number, number],
  order: Uint32Array,
): Uint32Array {
  tree.writeOrder(towardEye, order)
  const indexes = new Uint32Array(order.length * 3)
  for (let i = 0, o = 0; i < order.length; i++) {
    const first = order[i]! * 3
    indexes[o++] = first
    indexes[o++] = first + 1
    indexes[o++] = first + 2
  }
  return indexes
}
