// A reversible byte filter for the *code* streams of a large WASM.
// The opcode hints improve Brotli locality. They do not have to parse
// instructions correctly and even a stream cut inside a LEB round-trips.
export function operandChannel(byte) {
  if (byte >= 32 && byte <= 36) return 1 // local or global
  if (byte === 65 || byte === 66) return 2 // integer constant
  return byte >= 40 && byte <= 62 ? 3 : 0 // memory offset
}

export const operandHeaderSize = 12
export function restoreOperands(source, header, output) {
  const size = output.length
  const fail = () => {
    throw new Error('Invalid Brotli WASM operand stream')
  }
  if (source.length !== size || header.length !== operandHeaderSize) fail()
  const view = new DataView(header.buffer, header.byteOffset, header.byteLength)
  const a = view.getUint32(0, true),
    b = view.getUint32(4, true),
    c = view.getUint32(8, true)
  if (!a || a > b || b > c || c > size) fail()
  const cursor = [0, a, b, c],
    end = [a, b, c, size]
  let i = 0
  while (i < size) {
    if (cursor[0] === end[0]) fail()
    const op = source[cursor[0]++]
    output[i++] = op
    const channel = operandChannel(op)
    if (!channel) continue
    // For a memory hint the alignment word stays in the primary stream.
    for (let part = channel === 3 ? 1 : 0; part >= 0; part--) {
      const k = part ? 0 : channel
      while (i < size) {
        if (cursor[k] === end[k]) fail()
        const value = source[cursor[k]++]
        output[i++] = value
        if (value < 128) break
      }
    }
  }
  if (cursor.some((pos, k) => pos !== end[k])) fail()
}
