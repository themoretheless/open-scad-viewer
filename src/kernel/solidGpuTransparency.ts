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
  data: Float32Array | null
  buffer: GPUBuffer | null
} {
  const { device, packed, transparentTriangles, dragOffsets, ranges, vertexBuffer } = options
  if (!device || !packed || !transparentTriangles.length) {
    return { tree: null, data: null, buffer: null }
  }
  const fragments: TransparentFragment[] = new Array(transparentTriangles.length)
  for (let ti = 0; ti < transparentTriangles.length; ti++) {
    const t = transparentTriangles[ti]!
    const delta = dragOffsets.get(t.body)
    const dx = delta ? delta[0] : 0,
      dy = delta ? delta[1] : 0,
      dz = delta ? delta[2] : 0
    const v0 = new Array<number>(13),
      v1 = new Array<number>(13),
      v2 = new Array<number>(13)
    const b0 = t.first * 13,
      b1 = b0 + 13,
      b2 = b0 + 26
    v0[0] = packed[b0]! + dx
    v0[1] = packed[b0 + 1]! + dy
    v0[2] = packed[b0 + 2]! + dz
    v1[0] = packed[b1]! + dx
    v1[1] = packed[b1 + 1]! + dy
    v1[2] = packed[b1 + 2]! + dz
    v2[0] = packed[b2]! + dx
    v2[1] = packed[b2 + 1]! + dy
    v2[2] = packed[b2 + 2]! + dz
    for (let k = 3; k < 13; k++) {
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
      for (let i = 0; i < 3; i++) packed[(triangle.first + i) * 13 + 12] = 1
    options.onPromotedOpaque(transparentTriangles.length * 3)
    if (vertexBuffer) {
      const display = new Float32Array(packed)
      for (const [id, delta] of dragOffsets) {
        const range = ranges.get(id)!
        for (let i = 0; i < range.count; i++)
          for (let k = 0; k < 3; k++) {
            const j = (range.start + i) * 13 + k
            display[j] = display[j]! + delta[k]!
          }
      }
      device.queue.writeBuffer(vertexBuffer, 0, display)
    }
    return { tree: null, data: null, buffer: null }
  }
  const data = new Float32Array(tree.fragmentCount * 3 * 13)
  const buffer = tree.fragmentCount
    ? device.createBuffer({
        size: tree.fragmentCount * 3 * 13 * 4,
        usage: GPUBufferUsage.VERTEX | GPUBufferUsage.COPY_DST,
      })
    : null
  return { tree, data, buffer }
}
