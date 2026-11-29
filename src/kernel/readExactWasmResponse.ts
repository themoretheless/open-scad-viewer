export async function readExactWasmResponse(
  response: Response,
  byteLength: number,
  signal: AbortSignal,
): Promise<Uint8Array<ArrayBuffer>> {
  if (!response.ok || !response.body) throw new Error('Missing WASM response body')
  if (signal.aborted) {
    void response.body.cancel().catch(() => {})
    throw new Error('WASM fetch aborted')
  }
  const reader = response.body.getReader()
  const cancel = () => {
    void reader.cancel().catch(() => {})
  }
  signal.addEventListener('abort', cancel, { once: true })
  const bytes = new Uint8Array(byteLength)
  let offset = 0
  try {
    for (;;) {
      const { done, value } = await reader.read()
      if (done) break
      if (value.byteLength > bytes.length - offset) throw new Error('WASM response exceeds artifact size')
      bytes.set(value, offset)
      offset += value.byteLength
    }
    if (offset !== bytes.length) throw new Error('Truncated WASM response')
  } finally {
    signal.removeEventListener('abort', cancel)
    cancel()
    reader.releaseLock()
  }
  return bytes
}
