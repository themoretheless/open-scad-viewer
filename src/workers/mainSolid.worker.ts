import { setOptionalWasmCompiler } from '../kernel/wasmCompilation'
import { compileStreamingWasm } from '../kernel/wasmStreaming'
import { createMainSolidWorkerHandler } from '../kernel/mainSolidWorkerRuntime'
import { warmGeometryKernel } from '../kernel/geometry/kernel'
import artifactIdentity from '../generated/geometry-kernels/identity'
import type { MainSolidProgressMessage, MainSolidResponse } from '../kernel/mainSolidProtocol'
// This browser worker composition root opts into bounded, digest-verified fetch.
// Missing or mismatched assets retain the embedded kernel fallback.
setOptionalWasmCompiler((url, identity) => compileStreamingWasm(url, identity, true))
const post = (message: MainSolidResponse | MainSolidProgressMessage, transfer?: ArrayBuffer[]) =>
  transfer?.length ? self.postMessage(message, { transfer }) : self.postMessage(message)
const handle = createMainSolidWorkerHandler(post, post)
let started = false
self.addEventListener('message', event => {
  if (event.data?.kind === 'solidKernelBootstrap') {
    if (!started) {
      started = true
      const { module, identity } = event.data
      if (
        module instanceof WebAssembly.Module &&
        identity?.sha256 === artifactIdentity.sha256 &&
        identity?.byteLength === artifactIdentity.byteLength
      ) {
        // The first command joins this warmup. If preparation fails early,
        // normal command startup can retry from the embedded artifact.
        void warmGeometryKernel(module).catch(() => {})
      }
    }
    return
  }
  started = true
  void handle(event.data)
})
