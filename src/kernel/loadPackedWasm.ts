import { readExactWasmResponse } from './readExactWasmResponse'
import { compileWasmArtifact, snapshotWasmIdentity, type WasmArtifactIdentity } from './wasmArtifact'
import { unpackWasm } from './wasmPacking'

/** The packed asset and its decoded module have separate length contracts. */
export async function loadPackedWasm(url: string, size: number, expected: WasmArtifactIdentity) {
  const identity = snapshotWasmIdentity(expected)
  if (!Number.isSafeInteger(size) || size < 5 || size > 20 * 1024 * 1024) throw new Error('Invalid packed WASM size')
  const controller = new AbortController()
  const timer = setTimeout(() => controller.abort(), 30_000)
  try {
    const { signal } = controller
    const packed = await readExactWasmResponse(await fetch(url, { signal }), size, signal)
    if (new DataView(packed.buffer).getUint32(0, true) !== identity.byteLength)
      throw new Error('Incorrect decoded WASM length')
    return compileWasmArtifact(unpackWasm(packed), identity)
  } finally {
    clearTimeout(timer)
  }
}
