import {setOptionalWasmCompiler} from '../kernel/wasmCompilation'
import {compileStreamingWasm} from '../kernel/wasmStreaming'
import {warmGeometryKernel} from '../kernel/geometry/kernel'
import {createMainSolidWorkerHandler} from '../kernel/mainSolidWorkerRuntime'
import type {MainSolidProgressMessage,MainSolidResponse} from '../kernel/mainSolidProtocol'
// This browser worker composition root opts into bounded, digest-verified fetch.
// Missing or mismatched assets retain the embedded kernel fallback.
setOptionalWasmCompiler((url,identity)=>compileStreamingWasm(url,identity,true))
const post=(message:MainSolidResponse|MainSolidProgressMessage,transfer?:ArrayBuffer[])=>transfer?.length?self.postMessage(message,{transfer}):self.postMessage(message)
const handle=createMainSolidWorkerHandler(post,post)
self.addEventListener('message',event=>{
 if(event.data==='cad-warmup'){
  // A real request shares an in-flight warmup and reports its own startup failure.
  void warmGeometryKernel().catch(()=>{})
  return
 }
 void handle(event.data)
})
