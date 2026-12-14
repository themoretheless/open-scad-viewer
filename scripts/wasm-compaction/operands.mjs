import { operandChannel, operandHeaderSize } from '../../src/kernel/wasmOperands.mjs'

// Count first so a 16 MiB block only needs one equal-sized staging buffer.
export function separateOperands(input) {
  function scan(pos, output) {
    let i = 0
    while (i < input.length) {
      const op = input[i++]
      if (output) output[pos[0]] = op
      pos[0]++
      const channel = operandChannel(op)
      if (!channel) continue
      for (let part = channel === 3 ? 1 : 0; part >= 0; part--) {
        const k = part ? 0 : channel
        while (i < input.length) {
          const x = input[i++]
          if (output) output[pos[k]] = x
          pos[k]++
          if (x < 128) break
        }
      }
    }
  }
  const lengths = [0, 0, 0, 0]
  scan(lengths)
  const header = Buffer.alloc(operandHeaderSize)
  const offsets = [0]
  for (let i = 1; i < 4; i++) {
    offsets[i] = offsets[i - 1] + lengths[i - 1]
    header.writeUInt32LE(offsets[i], (i - 1) * 4)
  }
  const bytes = Buffer.alloc(input.length)
  scan(offsets, bytes)
  return { header, bytes }
}
