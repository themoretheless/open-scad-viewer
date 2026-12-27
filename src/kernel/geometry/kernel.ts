/** Synchronous host boundary for the own Rust geometry libraries; no geometry fallback. */
import { encodeBinary } from '../../core/valueBinaryCodec'
import { decodePacked, writeLinear } from '../wasmHost'
import { compileGeometryKernelArtifact, compileGeometryKernelArtifactSync } from './kernelCompilation'
import artifactIdentity from '../../generated/geometry-kernels/identity'
import {
  assertGeometryLeaseCurrent,
  bumpGeometryKernelEpoch,
  cancelGeometryKernel,
  geometryKernelEpoch,
  isGeometryKernelCancelled,
  issueGeometryLease,
  publishLastKnownGood,
  readLastKnownGood,
  releaseGeometryLease,
  resetGeometryKernelCancel,
  GeometryLeaseError,
  type GeometryLease,
  type LastKnownGoodSnapshot,
} from './kernelLeases'
import { attachKernelWatch, kernelWatchRefusal, type WatchedKernel } from './kernelWatch'

export {
  assertGeometryLeaseCurrent,
  bumpGeometryKernelEpoch,
  cancelGeometryKernel,
  geometryKernelEpoch,
  isGeometryKernelCancelled,
  issueGeometryLease,
  publishLastKnownGood,
  readLastKnownGood,
  releaseGeometryLease,
  resetGeometryKernelCancel,
  GeometryLeaseError,
  type GeometryLease,
  type LastKnownGoodSnapshot,
}

export class GeometryKernelError extends Error {
  /** B-rep edges of the request the refusal is about, when the kernel names them. */
  readonly edges: readonly number[]
  constructor(
    public readonly code: string,
    message: string,
    edges: readonly number[] = [],
  ) {
    super(message)
    this.name = 'GeometryKernelError'
    this.edges = edges
  }
}
export class NurbsCurveError extends GeometryKernelError {
  constructor(
    public override readonly code: 'NURBS_INVALID_INPUT' | 'NURBS_RESOURCE_LIMIT' | 'NURBS_NUMERIC_ERROR',
    message: string,
  ) {
    super(code, message)
    this.name = 'NurbsCurveError'
  }
}
interface KernelExports extends WatchedKernel, WebAssembly.Exports {
  memory: WebAssembly.Memory
  abi_mesh_decode(format: number, ptr: number, len: number): bigint
  abi_mesh_soup_render(ptr: number, len: number): bigint
  abi_alloc(len: number): number
  abi_free(ptr: number, len: number): void
  abi_request(op: number, ptr: number, len: number): bigint
  abi_mesh_field(ptr: number, field: number): number
  abi_mesh_free(ptr: number): void
  abi_import_mesh(stride: number, vp: number, vl: number, ip: number, il: number, fmt: number): bigint
  abi_bvh_build(stride: number, leaf: number, vp: number, vl: number, ip: number, il: number): bigint
  abi_picking_create(stride: number, leaf: number, vp: number, vl: number, ip: number, il: number): bigint
  abi_solid_placement(vp: number, vl: number, ip: number, il: number, mp: number, ml: number, fmt: number): bigint
  abi_export_alloc(len: number): number
  abi_export_prepare(
    vp: number,
    vl: number,
    ip: number,
    il: number,
    mp: number,
    ml: number,
    float32: number,
    fmt: number,
  ): bigint
  abi_export_append(
    handle: number,
    vp: number,
    vl: number,
    ip: number,
    il: number,
    mp: number,
    ml: number,
    fmt: number,
  ): bigint
  abi_semantic_edges(
    vp: number,
    vl: number,
    ip: number,
    il: number,
    mfp: number,
    mfl: number,
    mtp: number,
    mtl: number,
    weld: number,
    creaseDotThreshold: number,
  ): bigint
  abi_render_mesh(id: number, creaseCosine: number): bigint
  abi_transparent_bsp(
    width: number,
    vp: number,
    vl: number,
    limit: number,
    operations: number,
    tolerance: number,
  ): bigint
  abi_surface_groups(stride: number, vp: number, vl: number, ip: number, il: number, angleDegrees: number): bigint
  abi_analyze_solid(id: number, normalCosine: number, edgeCosine: number, leaf: number): bigint
  abi_solid_analysis_start(id: number, normalCosine: number, edgeCosine: number, leaf: number): bigint
  abi_solid_analysis_step(job: number): bigint
  abi_solid_analysis_cancel(job: number): void
  abi_job_boolean_start(idsPtr: number, idsLen: number, op: number): bigint
  abi_job_render_start(id: number, creaseCosine: number): bigint
  abi_job_step(job: number, budget: number): bigint
  abi_job_cancel(job: number): void
  abi_array_field(handle: number, slot: number): number
  abi_array_free(handle: number): void
  abi_manifold_abi_version(): number
  abi_manifold_check(vp: number, vl: number, ip: number, il: number, fmt: number, sliverArea: number): bigint
  abi_manifold_repair(
    vp: number,
    vl: number,
    ip: number,
    il: number,
    fmt: number,
    epsilon: number,
    mode: number,
    removeIsolated: number,
  ): bigint
  abi_manifold_metrics(vp: number, vl: number, ip: number, il: number, fmt: number): bigint
  abi_manifold_diagnostics(
    vp: number,
    vl: number,
    ip: number,
    il: number,
    fmt: number,
    density: number,
    minThickness: number,
    clearanceThreshold: number,
    maxWork: number,
  ): bigint
  abi_manifold_boolean(
    aVp: number,
    aVl: number,
    aIp: number,
    aIl: number,
    aFmt: number,
    bVp: number,
    bVl: number,
    bIp: number,
    bIl: number,
    bFmt: number,
    op: number,
    weldEpsilon: number,
    relativeTolerance: number,
    maxWork: number,
    aFaces: number,
    bFaces: number,
  ): bigint
  abi_certified_error_add(a: number, b: number): number
  abi_certified_error_mul(a: number, b: number): number
  abi_certified_error_sqrt_two(value: number): number
  abi_smooth_triangle_list(vp: number, vl: number, ip: number, il: number, fmt: number, cosCrease: number): bigint
  abi_fill_vertex_normals(vp: number, vl: number, ip: number, il: number): bigint
  abi_expand_flat_triangles(vp: number, vl: number, ip: number, il: number, fmt: number): bigint
}
declare const __G1_SHARED_GEOMETRY_MODULE__: boolean
const sharedModuleRequired = typeof __G1_SHARED_GEOMETRY_MODULE__ !== 'undefined' && __G1_SHARED_GEOMETRY_MODULE__
let wasm: KernelExports
let initialized = false
let wasmMemory: WebAssembly.Memory
let readingCadMesh = false
let warming: Promise<void> | undefined
/** Compile before interactive use. Never replace an instance owning live handles. */
export function warmGeometryKernel(): Promise<void> {
  if (initialized) return Promise.resolve()
  warming ??= (async () => {
    if (sharedModuleRequired) throw new Error('Qualification Worker requires verified host module bootstrap')
    const module = await compileGeometryKernelArtifact()
    // Instantiate asynchronously as well: browsers refuse a synchronous instantiation of a module over
    // 8 MB on the main thread, which is where the viewport and the Solid workspace warm the kernel.
    const instance = await WebAssembly.instantiate(module)
    // A synchronous caller may have initialized the runtime while compilation
    // was pending. Its native snapshots must remain attached to that instance.
    if (!initialized) {
      wasm = instance.exports as KernelExports
      wasmMemory = wasm.memory
      initialized = true
    }
  })().finally(() => {
    warming = undefined
  })
  return warming
}
/** Private Worker bootstrap boundary. The parent compiles and verifies the
 * released bytes before posting this immutable module. Model source has only
 * the evaluate/cancel protocol and cannot mint or post this host capability.
 * Each invocation creates a distinct instance, memory and native handle arena.
 */
export function installGeometryKernelFromTrustedHost(
  module: WebAssembly.Module,
  identity: { sha256: string; byteLength: number },
): Promise<void> {
  if (
    !sharedModuleRequired ||
    typeof window !== 'undefined' ||
    typeof self === 'undefined' ||
    typeof (self as unknown as { importScripts?: unknown }).importScripts !== 'function'
  ) {
    return Promise.reject(new Error('Host module bootstrap is qualification-worker-only'))
  }
  if (initialized || warming) return Promise.reject(new Error('Duplicate geometry module bootstrap'))
  if (
    !(module instanceof WebAssembly.Module) ||
    identity.sha256 !== artifactIdentity.sha256 ||
    identity.byteLength !== artifactIdentity.byteLength
  )
    return Promise.reject(new Error('Invalid geometry module bootstrap'))
  warming = WebAssembly.instantiate(module)
    .then(instance => {
      const exports = instance.exports as KernelExports
      if (
        !(exports.memory instanceof WebAssembly.Memory) ||
        typeof exports.abi_alloc !== 'function' ||
        typeof exports.abi_free !== 'function' ||
        typeof exports.abi_request !== 'function'
      ) {
        throw new Error('Geometry module bootstrap lacks native ABI')
      }
      wasm = exports
      wasmMemory = wasm.memory
      initialized = true
    })
    .finally(() => {
      warming = undefined
    })
  return warming
}
/** True once an instance exists, so main-thread callers can avoid the synchronous compile path. */
export function isGeometryKernelReady(): boolean {
  return initialized
}
function initialize(): void {
  if (readingCadMesh) throw new Error('WASM calls are not allowed while reading a borrowed CAD mesh')
  if (initialized) return
  if (typeof window !== 'undefined') {
    throw new Error('Geometry kernel must be warmed with warmGeometryKernel() before use on the main thread')
  }
  if (sharedModuleRequired) throw new Error('Qualification Worker requires verified host module bootstrap')
  wasm = new WebAssembly.Instance(compileGeometryKernelArtifactSync()).exports as KernelExports
  wasmMemory = wasm.memory
  initialized = true
}
function takeResponse(packed: bigint): unknown {
  return decodePacked(wasmMemory, (pointer, size) => wasm.abi_free(pointer, size), packed)
}
function request(op: number, value: unknown): unknown {
  initialize()
  attachKernelWatch(wasm)
  const bytes = encodeBinary(value, { denseArrays: true }),
    ptr = writeLinear(wasmMemory, len => wasm.abi_alloc(len), bytes)
  if (!ptr) throw new Error('WASM request allocation failed')
  let response: unknown
  try {
    response = takeResponse(wasm.abi_request(op, ptr, bytes.length))
  } catch (error) {
    throw kernelWatchRefusal() ?? error
  } finally {
    wasm.abi_free(ptr, bytes.length)
  }
  const refusal = kernelWatchRefusal()
  if (refusal) throw refusal
  return response
}
export function decodeNurbsResult<T>(result: unknown): T {
  const envelope = result as { ok: boolean; value: T; error: { code: string; message: string; edges?: number[] } }
  if (!envelope.ok) {
    const { code, message, edges } = envelope.error
    throw code.startsWith('NURBS_')
      ? new NurbsCurveError(code as never, message)
      : new GeometryKernelError(code, message, edges)
  }
  return envelope.value
}
/** Release the owned wheel build even when cancellation has closed the computation lease. */
export function cancelWheelBuild(job: number): void {
  decodeNurbsResult(request(0, { op: 'za_wheel_cancel', job }))
}

export function callGeometryRust<T>(op: string, args: object): T {
  if (isGeometryKernelCancelled()) {
    throw new GeometryLeaseError('Geometry kernel cancelled; refuse WASM request')
  }
  return decodeNurbsResult<T>(request(0, { op, ...args }))
}

export function createRustSurfaceEvaluator(surface: object) {
  const id = decodeNurbsResult<number>(request(6, surface))
  let disposed = false
  return {
    evaluate(u: number, v: number) {
      if (disposed) throw new Error('NURBS surface evaluator is disposed.')
      return request(7, { id, u, v })
    },
    free() {
      if (!disposed) {
        request(8, { id })
        disposed = true
      }
    },
  }
}

export interface CadMeshViews {
  readonly positions: Float64Array
  readonly indices: Uint32Array
  readonly faceIds: Uint32Array
}
/** Internal synchronous borrow: do not retain or mutate these views. The caller
 * must build its owned renderer buffers before returning. No WASM calls or await
 * are permitted while the views exist, because memory.grow invalidates them. */
export function withCadMesh<T>(id: number, read: (mesh: CadMeshViews) => T): T {
  initialize()
  if (!Number.isInteger(id) || id < 1 || id > 0xffffffff)
    throw new GeometryKernelError('GEOMETRY_INVALID_INPUT', 'Invalid CAD handle')
  const snapshot = decodeNurbsResult<number>(request(9, { id }))
  try {
    // Allocation above may grow memory. Never cache memory.buffer between calls.
    const buffer = wasmMemory.buffer
    const mesh: CadMeshViews = {
      positions: new Float64Array(buffer, wasm.abi_mesh_field(snapshot, 0), wasm.abi_mesh_field(snapshot, 1)),
      indices: new Uint32Array(buffer, wasm.abi_mesh_field(snapshot, 2), wasm.abi_mesh_field(snapshot, 3)),
      faceIds: new Uint32Array(buffer, wasm.abi_mesh_field(snapshot, 4), wasm.abi_mesh_field(snapshot, 5)),
    }
    readingCadMesh = true
    const result = read(mesh)
    if (result instanceof Promise) throw new TypeError('CAD mesh reader must be synchronous')
    return result
  } finally {
    readingCadMesh = false
    wasm.abi_mesh_free(snapshot)
  }
}
/** Vertex transport formats for the dual-format ingestion ABI (abi.rs). */
export const KERNEL_FMT_F32 = 0
export const KERNEL_FMT_F64 = 1
/** Transport format tag for an uploaded vertex/matrix buffer. */
export function kernelVertexFormat(view: Float32Array | Float64Array): number {
  return view.BYTES_PER_ELEMENT === 8 ? KERNEL_FMT_F64 : KERNEL_FMT_F32
}

/** Packed input is copied into temporary linear-memory buffers and validated by Rust.
 * f64 buffers are ingested without an f32 round-trip; f32 stays the legacy path. */
export function importCadMesh(stride: number, vertices: Float32Array | Float64Array, indices: Uint32Array): number {
  initialize()
  if (!Number.isInteger(stride) || stride < 3 || stride > 64)
    throw new GeometryKernelError('GEOMETRY_INVALID_INPUT', 'Invalid mesh vertex stride')
  let vp = 0,
    ip = 0
  try {
    vp = wasm.abi_alloc(vertices.byteLength)
    ip = wasm.abi_alloc(indices.byteLength)
    if (!vp || !ip) throw new GeometryKernelError('GEOMETRY_RESOURCE_LIMIT', 'Mesh exceeds transport limit')
    new Uint8Array(wasmMemory.buffer, vp, vertices.byteLength).set(
      new Uint8Array(vertices.buffer, vertices.byteOffset, vertices.byteLength),
    )
    new Uint8Array(wasmMemory.buffer, ip, indices.byteLength).set(
      new Uint8Array(indices.buffer, indices.byteOffset, indices.byteLength),
    )
    return decodeNurbsResult<number>(
      takeResponse(wasm.abi_import_mesh(stride, vp, vertices.length, ip, indices.length, kernelVertexFormat(vertices))),
    )
  } finally {
    if (ip) wasm.abi_free(ip, indices.byteLength)
    if (vp) wasm.abi_free(vp, vertices.byteLength)
  }
}

/** Low-level access for raw-buffer analysis bindings (services/geometry/meshAnalysis). */
export function kernelRuntime(): {
  exports: KernelExports
  memory: WebAssembly.Memory
  takeResponse: (packed: bigint) => unknown
} {
  initialize()
  return { exports: wasm, memory: wasmMemory, takeResponse }
}
