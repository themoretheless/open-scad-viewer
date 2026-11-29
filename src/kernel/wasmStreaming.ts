import { readExactWasmResponse } from './readExactWasmResponse'
import { compileWasmArtifact, snapshotWasmIdentity, type WasmArtifactIdentity } from './wasmArtifact'

// Streaming is optional: a stalled response must not block the embedded kernel.
const STREAMING_TIMEOUT_MS = 2_000

export async function compileStreamingWasm(
  url: string,
  expected?: WasmArtifactIdentity,
  workerNetworkOptIn = false,
): Promise<WebAssembly.Module | null> {
  if (typeof window === 'undefined' && !workerNetworkOptIn) return null
  if (typeof fetch !== 'function' || (!expected && typeof WebAssembly.compileStreaming !== 'function')) return null
  const controller = new AbortController()
  let timer: ReturnType<typeof setTimeout> | undefined
  try {
    const deadline = new Promise<null>(resolve => {
      timer = setTimeout(() => resolve(null), STREAMING_TIMEOUT_MS)
    })
    const identity = expected ? snapshotWasmIdentity(expected) : undefined
    const response = fetch(url, { signal: controller.signal })
    // Bound artifacts are verified before compilation; no unverified module is published.
    const compilation = identity
      ? response
          .then(body => readExactWasmResponse(body, identity.byteLength, controller.signal))
          .then(bytes => compileWasmArtifact(bytes, identity))
      : WebAssembly.compileStreaming(response)
    return await Promise.race([compilation, deadline])
  } catch {
    return null
  } finally {
    clearTimeout(timer)
    // Also releases a body still being fetched after early compilation failure.
    controller.abort()
  }
}
