// The isolated browser harness serves the same bounded Brotli streams as the
// application. Only the host fetches them; each worker receives a verified module.
import { readExactWasmResponse } from '../readExactWasmResponse'
import packedUrl, { packedLength } from 'virtual:qualification-geometry-pack'
import identity from '../../generated/geometry-kernels/identity'
import { compileWasmArtifact } from '../wasmArtifact'
import { unpackBrotliWasm } from '../wasmBrotliPacking'

export async function compileGeometryKernelArtifact(): Promise<WebAssembly.Module> {
  const signal = AbortSignal.timeout(10_000)
  const response = await fetch(packedUrl, { redirect: 'error', signal })
  const bytes = await readExactWasmResponse(response, packedLength, signal)
  return compileWasmArtifact(unpackBrotliWasm(bytes), identity)
}
