//! Linear-memory ABI core. The host owns request buffers and frees every response.
//! The `geometry-wasm` shell adds the extern "C" surface.
use super::*;
use std::cell::RefCell;

/// Language frontends ship as their own module (`languages-wasm`); the host routes their operations
/// there. Keeping the numbers reserved here makes a misrouted call explicit instead of silent.
fn language_abi(_op: u32, _value: Value) -> Value {
    json!({"ok":false,"error":{"code":"GEOMETRY_FEATURE","message":"Language frontends live in the language kernel"}})
}
thread_local! {static SAMPLERS:RefCell<Vec<Option<SurfaceSampler>>>=const{RefCell::new(Vec::new())};}
const LIMIT: usize = 32 * 1024 * 1024;
/// Byte ceiling of the export staging allocator (`abi_export_alloc`).
const EXPORT_LIMIT: usize = 128 * 1024 * 1024;
/// Element ceiling for export vertex buffers: 16M f32 = 64 MiB (legacy),
/// 16M f64 = 128 MiB — the dual-format widening doubles bytes, not vertices.
const EXPORT_VERTEX_LIMIT: usize = EXPORT_LIMIT / 8;

pub fn abi_alloc(len: usize) -> usize {
    if len > LIMIT {
        return 0;
    }
    Box::into_raw(vec![0u8; len].into_boxed_slice()) as *mut u8 as usize
}
/// Export-only staging: 750,000 expanded triangles need 108 MB of stride-6
/// f64 input (54 MB in the legacy f32 format).
/// Keeps the general request allocator's 32 MiB ceiling unchanged.
pub fn abi_export_alloc(len: usize) -> usize {
    if len > EXPORT_LIMIT {
        return 0;
    }
    Box::into_raw(vec![0u8; len].into_boxed_slice()) as *mut u8 as usize
}
/// # Safety
/// Pointers must reference live buffers allocated by this module, with their exact lengths.
/// Mesh pointers must come from operation 9; freeing consumes them exactly once.
pub unsafe fn abi_free(ptr: usize, len: usize) {
    if ptr != 0 {
        // A packed response Vec may have capacity > length (amortized growth);
        // its true capacity is recorded by `packed`. Everything else allocated
        // here (`abi_alloc`, `abi_export_alloc`, boxed slices) has
        // capacity == length, which is the fallback.
        let cap = RESPONSE_CAPS.with(|caps| {
            let mut caps = caps.borrow_mut();
            match caps.iter().position(|&(p, _)| p == ptr) {
                Some(index) => caps.swap_remove(index).1,
                None => len,
            }
        });
        unsafe { drop(Vec::from_raw_parts(ptr as *mut u8, len, cap)) }
    }
}
thread_local! {static LAST_RESPONSE: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };}
// Capacities of packed responses not yet freed. `encode_binary` grows its Vec
// amortized, so capacity usually exceeds length. Hosts normally free a response
// before the next request, but one that issues another request first must not
// make `abi_free` rebuild the older Vec with the wrong layout, so every live
// response keeps its own entry. Buffers without an entry (request/staging
// allocations from `abi_alloc`, boxed slices) have capacity == length.
thread_local! {static RESPONSE_CAPS: std::cell::RefCell<Vec<(usize, usize)>> = const { std::cell::RefCell::new(Vec::new()) };}
/// Native hosts fetch responses through these (the packed u64 return truncates
/// the pointer to 32 bits, which only wasm32 linear memory can promise).
pub fn abi_response_ptr() -> usize {
    LAST_RESPONSE.with(|last| last.get().0)
}
pub fn abi_response_len() -> usize {
    LAST_RESPONSE.with(|last| last.get().1)
}
fn packed(v: Value) -> u64 {
    let mut bytes = value_codec::encode_binary(&v).unwrap_or_else(|_| {
        value_codec::encode_binary(&json!({
            "ok": false,
            "error": {
                "code": "GEOMETRY_RESOURCE_LIMIT",
                "message": "Response exceeds transport limit"
            }
        }))
        .unwrap_or_default()
    });
    let len = bytes.len();
    let cap = bytes.capacity();
    let ptr = bytes.as_mut_ptr() as usize;
    // Hand the Vec allocation over without the boxed-slice shrink (realloc +
    // copy of the whole megabyte-sized response). `abi_free` reconstructs it
    // via `Vec::from_raw_parts(ptr, len, cap)` using the recorded capacity.
    std::mem::forget(bytes);
    LAST_RESPONSE.with(|last| last.set((ptr, len)));
    if cap != len {
        RESPONSE_CAPS.with(|caps| caps.borrow_mut().push((ptr, cap)));
    }
    ((len as u64) << 32) | ptr as u64
}
fn geometry(result: Result<Value>) -> Value {
    match result {
        Ok(value) => json!({"ok":true,"value":value}),
        Err(error) => json!({"ok":false,"error":crate::error_json(&error)}),
    }
}
/// # Safety
/// Pointers must reference live buffers allocated by this module, with their exact lengths.
/// Mesh pointers must come from operation 9; freeing consumes them exactly once.
pub unsafe fn abi_request(op: u32, ptr: usize, len: usize) -> u64 {
    if len > LIMIT {
        return packed(geometry(Err(input("Request exceeds transport limit"))));
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr as *const u8, len) };
    let value = match value_codec::decode_binary(bytes) {
        Ok(v) => v,
        Err(e) => return packed(geometry(Err(input(e.to_string())))),
    };
    packed(match op {
        0 => geometry(dispatch(value)),
        1 | 2 | 3 | 4 | 5 | 10 | 11 => language_abi(op, value),
        6 => {
            let result: Result<Value> = (|| {
                let surface: Surface =
                    value_codec::from_value(value).map_err(|e| input(e.to_string()))?;
                let sampler = SurfaceSampler::new(&surface)?;
                SAMPLERS.with(|s| {
                    let mut s = s.borrow_mut();
                    let id = s.iter().position(Option::is_none).unwrap_or(s.len());
                    if id == s.len() {
                        s.push(Some(sampler));
                    } else {
                        s[id] = Some(sampler);
                    }
                    encode(id)
                })
            })();
            geometry(result)
        }
        7 => {
            let result: Result<Value> = (|| {
                let id = field::<usize>(&value, "id")?;
                let u = field(&value, "u")?;
                let v = field(&value, "v")?;
                SAMPLERS.with(|s| {
                    let s = s.borrow();
                    let sampler = s
                        .get(id)
                        .and_then(Option::as_ref)
                        .ok_or_else(|| input("Surface evaluator is disposed"))?;
                    encode(sampler.evaluate(u, v)?)
                })
            })();
            geometry(result)
        }
        8 => {
            let result: Result<Value> = (|| {
                let id = field::<usize>(&value, "id")?;
                SAMPLERS.with(|s| {
                    if let Some(s) = s.borrow_mut().get_mut(id) {
                        *s = None
                    }
                });
                Ok(Value::Null)
            })();
            geometry(result)
        }
        9 => {
            let result: Result<Value> = (|| {
                let id = field::<u32>(&value, "id")?;
                let mesh = mesh::export_buffers(id)?;
                encode(Box::into_raw(Box::new(mesh)) as usize)
            })();
            geometry(result)
        }
        _ => geometry(Err(input("Unknown ABI operation"))),
    })
}
/// # Safety
/// Pointers must reference live buffers allocated by this module, with their exact lengths.
/// Mesh pointers must come from operation 9; freeing consumes them exactly once.
pub unsafe fn abi_mesh_field(ptr: usize, field: u32) -> usize {
    let m = unsafe { &*(ptr as *const CadMeshBuffer) };
    match field {
        0 => m.positions_ptr(),
        1 => m.positions_len(),
        2 => m.indices_ptr(),
        3 => m.indices_len(),
        4 => m.face_ids_ptr(),
        5 => m.face_ids_len(),
        _ => 0,
    }
}
/// # Safety
/// Pointers must reference live buffers allocated by this module, with their exact lengths.
/// Mesh pointers must come from operation 9; freeing consumes them exactly once.
pub unsafe fn abi_mesh_free(ptr: usize) {
    if ptr != 0 {
        unsafe { drop(Box::from_raw(ptr as *mut CadMeshBuffer)) }
    }
}
/// Vertex transport formats for the dual-format ingestion ABI: `0` is the
/// legacy f32 layout, `1` passes f64 coordinates without an f32 round-trip.
const FMT_F32: u32 = 0;
const FMT_F64: u32 = 1;

/// Per-format element ceiling for a vertex buffer that must fit the general
/// request allocator (`LIMIT` bytes).
const fn vertex_limit(fmt: u32, bytes_limit: usize) -> usize {
    if fmt == FMT_F64 {
        bytes_limit / 8
    } else {
        bytes_limit / 4
    }
}

/// Copy an uploaded vertex/matrix buffer into an owned f64 Vec. Legacy f32
/// uploads are widened element-by-element (exact); f64 uploads are copied
/// without rounding. Rejects unknown format tags.
unsafe fn read_vertices_f64(fmt: u32, ptr: usize, len: usize) -> Result<Vec<f64>> {
    match fmt {
        FMT_F32 => Ok(unsafe { read_f32(ptr, len) }
            .into_iter()
            .map(|v| v as f64)
            .collect()),
        FMT_F64 => Ok(unsafe { read_pod(ptr, len) }),
        _ => Err(input("Unknown vertex transport format")),
    }
}

/// # Safety
/// Pointers must reference live buffers allocated by this module, with their exact lengths.
/// Mesh pointers must come from operation 9; freeing consumes them exactly once.
pub unsafe fn abi_import_mesh(
    stride: usize,
    vp: usize,
    vl: usize,
    ip: usize,
    il: usize,
    fmt: u32,
) -> u64 {
    if fmt > FMT_F64 || vl > vertex_limit(fmt, LIMIT) || il > LIMIT / 4 {
        return packed(geometry(Err(input("Mesh exceeds transport limit"))));
    }
    let vertices = match unsafe { read_vertices_f64(fmt, vp, vl) } {
        Ok(v) => v,
        Err(e) => return packed(geometry(Err(e))),
    };
    let indices = unsafe { read_u32(ip, il) };
    packed(geometry(
        import_cad_mesh(stride, &vertices, &indices).and_then(encode),
    ))
}

/// Copy a caller-owned typed buffer into an owned `Vec` with one bulk memcpy.
/// Request buffers are byte-aligned, so the copy goes through `u8` pointers and
/// never assumes `T` alignment; `T` must be a plain-old-data type where every
/// bit pattern is a valid value (`f32`, `f64`, `u32`).
///
/// # Safety
/// `ptr` must be readable for `len * size_of::<T>()` bytes for the duration of
/// the call, or `len` must be zero.
#[inline]
unsafe fn read_pod<T: Copy>(ptr: usize, len: usize) -> Vec<T> {
    if len == 0 || ptr == 0 {
        return Vec::new();
    }
    let mut out = Vec::<T>::with_capacity(len);
    unsafe {
        std::ptr::copy_nonoverlapping(
            ptr as *const u8,
            out.as_mut_ptr() as *mut u8,
            len * std::mem::size_of::<T>(),
        );
        out.set_len(len);
    }
    out
}

#[inline]
unsafe fn read_f32(ptr: usize, len: usize) -> Vec<f32> {
    unsafe { read_pod(ptr, len) }
}

#[inline]
unsafe fn read_u32(ptr: usize, len: usize) -> Vec<u32> {
    unsafe { read_pod(ptr, len) }
}

/// Bake one display mesh into f64 Solid positions and outward triangle indices.
/// # Safety
/// Buffer ranges must be live caller-owned allocations; they are read only.
pub unsafe fn abi_solid_placement(
    vp: usize,
    vl: usize,
    ip: usize,
    il: usize,
    mp: usize,
    ml: usize,
    fmt: u32,
) -> u64 {
    if fmt > FMT_F64
        || vl > vertex_limit(fmt, LIMIT)
        || il > LIMIT / 4
        || ml > 16
        || (vl / 6)
            .checked_mul(24)
            .and_then(|v| il.checked_mul(4).and_then(|i| v.checked_add(i)))
            .is_none_or(|n| n > LIMIT)
    {
        return packed(geometry(Err(input(
            "Solid placement exceeds transport limit",
        ))));
    }
    let (vertices, matrix) = match (unsafe { read_vertices_f64(fmt, vp, vl) }, unsafe {
        read_vertices_f64(fmt, mp, ml)
    }) {
        (Ok(v), Ok(m)) => (v, m),
        (Err(e), _) | (_, Err(e)) => return packed(geometry(Err(e))),
    };
    let result =
        polygon_core::solid::placement::place(&vertices, &unsafe { read_u32(ip, il) }, &matrix)
            .map(|result| {
                result.map_or(0, |mesh| {
                    mesh_analysis::store(mesh_analysis::AnalysisBuffers::Placement {
                        positions: mesh.positions,
                        indices: mesh.indices,
                    })
                })
            })
            .and_then(encode);
    packed(geometry(result))
}

/// # Safety
/// All ranges must be live caller-owned buffers. Returns copied result views.
pub unsafe fn abi_export_prepare(
    vp: usize,
    vl: usize,
    ip: usize,
    il: usize,
    mp: usize,
    ml: usize,
    float32: u32,
    fmt: u32,
) -> u64 {
    if fmt > FMT_F64 || vl > EXPORT_VERTEX_LIMIT || il > 2_250_000 || ml > 16 || float32 > 1 {
        return packed(geometry(Err(input("Mesh export exceeds transport limit"))));
    }
    let (vertices, matrix) = match (unsafe { read_vertices_f64(fmt, vp, vl) }, unsafe {
        read_vertices_f64(fmt, mp, ml)
    }) {
        (Ok(v), Ok(m)) => (v, m),
        (Err(e), _) | (_, Err(e)) => return packed(geometry(Err(e))),
    };
    let result = mesh_io::export_prepare::prepare(
        &vertices,
        &unsafe { read_u32(ip, il) },
        &matrix,
        float32 == 1,
    )
    .map_err(legacy_mesh_error)
    .map(|mesh| {
        mesh_analysis::store(mesh_analysis::AnalysisBuffers::Export {
            positions: mesh.positions,
            indices: mesh.indices,
            normals: mesh.normals,
        })
    })
    .and_then(encode);
    packed(geometry(result))
}

/// # Safety
/// All ranges must be live caller-owned export staging buffers.
pub unsafe fn abi_export_append(
    handle: u32,
    vp: usize,
    vl: usize,
    ip: usize,
    il: usize,
    mp: usize,
    ml: usize,
    fmt: u32,
) -> u64 {
    if il > 2_250_000 {
        mesh_export_file::poison(handle);
        return packed(geometry(Err(Error::new(
            "MESH_EXPORT_TOO_MANY_TRIANGLES",
            "Export exceeds 750000 triangles",
        ))));
    }
    if fmt > FMT_F64 || vl > EXPORT_VERTEX_LIMIT || ml > 16 {
        mesh_export_file::poison(handle);
        return packed(geometry(Err(input("Mesh export exceeds transport limit"))));
    }
    let (vertices, matrix) = match (unsafe { read_vertices_f64(fmt, vp, vl) }, unsafe {
        read_vertices_f64(fmt, mp, ml)
    }) {
        (Ok(v), Ok(m)) => (v, m),
        (Err(e), _) | (_, Err(e)) => {
            mesh_export_file::poison(handle);
            return packed(geometry(Err(e)));
        }
    };
    let result = mesh_export_file::append(handle, &vertices, &unsafe { read_u32(ip, il) }, &matrix)
        .map(|()| Value::Null);
    packed(geometry(result))
}

/// Build the median-split BVH and return a result handle for `abi_array_field`.
/// Upload an immutable native picking snapshot using raw typed buffers.
/// # Safety
/// vp/vl and ip/il must reference live caller-owned buffers.
pub unsafe fn abi_picking_create(
    stride: usize,
    leaf: usize,
    vp: usize,
    vl: usize,
    ip: usize,
    il: usize,
) -> u64 {
    if vl > LIMIT / 4 || il > LIMIT / 4 {
        return packed(geometry(Err(input(
            "Picking upload exceeds transport limit",
        ))));
    }
    let vertices = unsafe { read_f32(vp, vl) };
    let indices = unsafe { read_u32(ip, il) };
    packed(geometry(
        super::mesh_picking::create(vertices, indices, stride, leaf).and_then(encode),
    ))
}

/// Build the median-split BVH and return a result handle for `abi_array_field`.
/// # Safety
/// vp/vl (f32 vertices) and ip/il (u32 indices) must reference live caller-owned
/// buffers; they are only read. stride/leaf are pre-clamped by the host.
pub unsafe fn abi_bvh_build(
    stride: usize,
    leaf: usize,
    vp: usize,
    vl: usize,
    ip: usize,
    il: usize,
) -> u64 {
    if !(3..=256).contains(&stride) || !(1..=64).contains(&leaf) {
        return packed(geometry(Err(input("Invalid BVH build parameters"))));
    }
    if vl > LIMIT / 4 || il > LIMIT / 4 {
        return packed(geometry(Err(input("Mesh exceeds transport limit"))));
    }
    let vertices = unsafe { read_f32(vp, vl) };
    let indices = unsafe { read_u32(ip, il) };
    let bvh = mesh_query::build_mesh_bvh(&vertices, &indices, stride, leaf);
    let handle = mesh_analysis::store(mesh_analysis::AnalysisBuffers::Bvh {
        bounds: bvh.bounds,
        nodes: bvh.nodes,
        triangles: bvh.triangles,
    });
    packed(geometry(encode(handle)))
}

/// Extract semantic edges and return a result handle for `abi_array_field`.
/// # Safety
/// All buffer pointers must reference live caller-owned buffers; they are only
/// read. Merge arrays are pre-validated by the host and may be empty.
#[allow(clippy::too_many_arguments)]
pub unsafe fn abi_semantic_edges(
    vp: usize,
    vl: usize,
    ip: usize,
    il: usize,
    mfp: usize,
    mfl: usize,
    mtp: usize,
    mtl: usize,
    weld: u32,
    crease_dot_threshold: f64,
) -> u64 {
    if vl > LIMIT / 4 || il > LIMIT / 4 || mfl > LIMIT / 4 || mtl > LIMIT / 4 {
        return packed(geometry(Err(input("Mesh exceeds transport limit"))));
    }
    let vertices = unsafe { read_f32(vp, vl) };
    let indices = unsafe { read_u32(ip, il) };
    let merge_from = unsafe { read_u32(mfp, mfl) };
    let merge_to = unsafe { read_u32(mtp, mtl) };
    let edges = mesh_topology::edges::extract_semantic_edges(
        &vertices,
        &indices,
        &merge_from,
        &merge_to,
        weld != 0,
        crease_dot_threshold,
    );
    let handle = mesh_analysis::store(mesh_analysis::AnalysisBuffers::Edges {
        indices: edges.indices,
        diagnostics: [
            edges.diagnostics.boundary,
            edges.diagnostics.crease,
            edges.diagnostics.non_manifold,
            edges.diagnostics.degenerate,
        ],
    });
    packed(geometry(encode(handle)))
}

/// Compute connected surface ids in caller-owned mesh buffers.
/// # Safety
/// Buffer ranges must reference live caller-owned allocations.
pub unsafe fn abi_surface_groups(
    stride: usize,
    vp: usize,
    vl: usize,
    ip: usize,
    il: usize,
    angle: f64,
) -> u64 {
    if vl > LIMIT / 4 || il > LIMIT / 4 {
        return packed(geometry(Err(input("Mesh exceeds transport limit"))));
    }
    let vertices = unsafe { read_f32(vp, vl) };
    let indices = unsafe { read_u32(ip, il) };
    packed(geometry(
        crate::mesh_surface_groups::surface_group_ids(stride, &vertices, &indices, angle)
            .map(|ids| mesh_analysis::store(mesh_analysis::AnalysisBuffers::SurfaceGroups { ids }))
            .and_then(encode),
    ))
}

/// Build the display mesh of a retained solid (crease-split normals, merge
/// pairs, face ids) inside the kernel and return a result handle for
/// `abi_array_field`. Reads no host memory; the handle is validated by the
/// solid store.
pub fn abi_render_mesh(id: u32, crease_cosine: f64) -> u64 {
    if !crease_cosine.is_finite() {
        return packed(geometry(Err(input("Invalid crease cosine"))));
    }
    packed(geometry(
        mesh::render_buffers(id, crease_cosine)
            .map(|mesh| mesh_analysis::store(mesh_analysis::AnalysisBuffers::Render(mesh)))
            .and_then(encode),
    ))
}

/// Display mesh, BVH and semantic edges from a retained solid, without host uploads.
pub fn abi_analyze_solid(id: u32, normal_cosine: f64, edge_cosine: f64, leaf: usize) -> u64 {
    if !normal_cosine.is_finite() || !edge_cosine.is_finite() || !(1..=64).contains(&leaf) {
        return packed(geometry(Err(input("Invalid solid analysis parameters"))));
    }
    packed(geometry(
        mesh_analysis::analyze_solid(id, normal_cosine, edge_cosine, leaf)
            .map(|analysis| mesh_analysis::store(mesh_analysis::AnalysisBuffers::Solid(analysis)))
            .and_then(encode),
    ))
}

/// Start an owned cooperative solid analysis; BVH traversal resumes via step.
pub fn abi_solid_analysis_start(id: u32, normal_cosine: f64, edge_cosine: f64, leaf: usize) -> u64 {
    if !normal_cosine.is_finite() || !edge_cosine.is_finite() || !(1..=64).contains(&leaf) {
        return packed(geometry(Err(input("Invalid solid analysis parameters"))));
    }
    packed(geometry(
        mesh_analysis::start_solid_analysis(id, normal_cosine, edge_cosine, leaf).and_then(encode),
    ))
}

pub fn abi_solid_analysis_step(job: u32) -> u64 {
    packed(geometry(
        mesh_analysis::step_solid_analysis(job).and_then(encode),
    ))
}

pub fn abi_solid_analysis_cancel(job: u32) {
    mesh_analysis::cancel_solid_analysis(job);
}

/// Unified long-job protocol (start/step/cancel). Start a cooperative n-ary
/// mesh Boolean over `ids_len` retained solid handles; `op` is 0 union,
/// 1 difference, 2 intersection. Returns a job handle; no Boolean work runs yet.
/// # Safety
/// `ids_ptr..ids_ptr + 4 * ids_len` must be a live caller-owned allocation.
pub unsafe fn abi_job_boolean_start(ids_ptr: usize, ids_len: usize, op: u32) -> u64 {
    if ids_len == 0 || ids_len > 20_000 {
        return packed(geometry(Err(input("Invalid Boolean operand count"))));
    }
    let op = match op {
        0 => mesh::BooleanJobOp::Union,
        1 => mesh::BooleanJobOp::Difference,
        2 => mesh::BooleanJobOp::Intersection,
        _ => return packed(geometry(Err(input("Invalid Boolean operation")))),
    };
    let ids = unsafe { read_u32(ids_ptr, ids_len) };
    packed(geometry(crate::kernel_jobs::start_boolean(&ids, op).and_then(encode)))
}

/// Start cooperative render preparation of a retained solid. Completion
/// returns an array-result handle laid out like `abi_render_mesh`.
pub fn abi_job_render_start(id: u32, crease_cosine: f64) -> u64 {
    packed(geometry(crate::kernel_jobs::start_render(id, crease_cosine).and_then(encode)))
}

/// Advance a job by at most `budget` cooperative units; returns progress or
/// the completed result (which consumes the job).
pub fn abi_job_step(job: u32, budget: u32) -> u64 {
    packed(geometry(crate::kernel_jobs::step(job, budget)))
}

/// Cancel a job and free all of its state. Idempotent.
pub fn abi_job_cancel(job: u32) {
    crate::kernel_jobs::cancel(job)
}

/// Read one pointer/length/diagnostic slot of a stored analysis result.
/// # Safety
/// The handle must reference a live array result (BVH, edges, placement, or export).
pub unsafe fn abi_array_field(handle: usize, slot: u32) -> usize {
    mesh_analysis::field(handle, slot)
}

/// Release a stored analysis result exactly once.
/// # Safety
/// The handle must reference a live array result; it is consumed by this call.
pub unsafe fn abi_array_free(handle: usize) {
    mesh_analysis::free(handle)
}

mod manifold;
pub use manifold::{abi_manifold_abi_version,abi_manifold_check,abi_manifold_repair,abi_manifold_metrics,abi_manifold_boolean,abi_manifold_diagnostics,DIAGNOSTICS_DEFAULT_WORK,MANIFOLD_ABI_VERSION,MANIFOLD_REPORT_SCHEMA,ManifoldReportSchema};


#[cfg(test)]
#[path = "tests/abi.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/abi_manifold_contract.rs"]
mod manifold_contract_tests;

/// Decode bounded mesh bytes without expanding each byte through the value codec.
/// # Safety
/// `ptr..ptr+len` must be a live allocation owned by this kernel.
pub unsafe fn abi_mesh_decode(format: u32, ptr: usize, len: usize) -> u64 {
    if len > 20_000_000 {
        return packed(geometry(Err(input("Mesh input exceeds byte budget"))));
    }
    let bytes = if len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(ptr as *const u8, len) }
    };
    let result = (|| {
        use mesh_io::import;
        let mesh = match format {
            0 => import::obj(bytes)?,
            1 => import::ply(bytes)?,
            2 => import::stl(bytes)?,
            3 => import::off(bytes)?,
            4 => {
                let positions = import::binary_stl(bytes)?
                    .into_iter()
                    .map(f64::from)
                    .collect::<Vec<_>>();
                let indices = (0..positions.len() / 3).collect();
                import::RawMesh { positions, indices }
            }
            _ => return Err(input("Unknown mesh decoder format")),
        };
        let indices = mesh
            .indices
            .into_iter()
            .map(|i| u32::try_from(i).map_err(|_| input("Import index exceeds u32")))
            .collect::<Result<Vec<_>>>()?;
        encode(mesh_analysis::store(
            mesh_analysis::AnalysisBuffers::Placement {
                positions: mesh.positions,
                indices,
            },
        ))
    })();
    packed(geometry(result))
}
/// Prepare display triangle soup into retained typed result buffers.
/// # Safety
/// `ptr` references `len` live f32 components owned by this kernel.
pub unsafe fn abi_mesh_soup_render(ptr: usize, len: usize) -> u64 {
    if len > 250_000 * 9 {
        return packed(geometry(Err(input("Triangle soup exceeds budget"))));
    }
    let positions = unsafe { read_f32(ptr, len) };
    let result = (|| {
        let soup = mesh_topology::soup::render(&positions)?;
        let discarded = soup.discarded;
        let handle = mesh_analysis::store(mesh_analysis::AnalysisBuffers::Render(
            crate::mesh::RenderMesh {
                vertices: soup.vertices,
                indices: soup.indices,
                merge_from: Vec::new(),
                merge_to: Vec::new(),
                face_ids: soup.face_ids,
            },
        ));
        encode(json!({"handle":handle,"discarded":discarded}))
    })();
    packed(geometry(result))
}

/// Build an owned transparency tree from packed f64 triangle attributes.
/// # Safety
/// vp/vl must reference a live caller-owned f64 buffer, read only.
pub unsafe fn abi_transparent_bsp(
    width: usize,
    vp: usize,
    vl: usize,
    limit: usize,
    operations: usize,
    tolerance: f64,
) -> u64 {
    if vl > LIMIT / 8
        || width > LIMIT / 24
        || limit > u32::MAX as usize
        || operations > u32::MAX as usize
    {
        return packed(geometry(Err(input(
            "Transparency input exceeds transport limit",
        ))));
    }
    let result = crate::transparent_bsp::buffers(
        width,
        unsafe { read_pod::<f64>(vp, vl) },
        geometry_ops::transparency::Limits {
            fragments: limit,
            operations,
            tolerance,
        },
    )
    .map(|v| mesh_analysis::store(mesh_analysis::AnalysisBuffers::Transparency(v)))
    .and_then(encode);
    packed(geometry(result))
}

/// Certified outward-rounded binary64 addition of nonnegative error bounds (`f64::NAN` on refusal).
pub fn abi_certified_error_add(a: f64, b: f64) -> f64 {
    nurbs_core::numerics::error_upper::add(a, b).unwrap_or(f64::NAN)
}

/// Certified outward-rounded binary64 multiplication of nonnegative error bounds (`f64::NAN` on refusal).
pub fn abi_certified_error_mul(a: f64, b: f64) -> f64 {
    nurbs_core::numerics::error_upper::multiply(a, b).unwrap_or(f64::NAN)
}

/// Certified outward-rounded binary64 sqrt(2) scaling of a nonnegative error bound (`f64::NAN` on refusal).
pub fn abi_certified_error_sqrt_two(value: f64) -> f64 {
    nurbs_core::numerics::error_upper::sqrt_two(value).unwrap_or(f64::NAN)
}

/// Expand an indexed mesh into a flat triangle list with crease-smoothed normals.
/// # Safety
/// vp/vl (vertices, format `fmt`) and ip/il (u32 indices) must reference live
/// caller-owned buffers; they are only read.
pub unsafe fn abi_smooth_triangle_list(
    vp: usize,
    vl: usize,
    ip: usize,
    il: usize,
    fmt: u32,
    cos_crease: f64,
) -> u64 {
    if fmt > FMT_F64 || vl > vertex_limit(fmt, LIMIT) || il > LIMIT / 4 || !cos_crease.is_finite() {
        return packed(geometry(Err(input("Mesh exceeds transport limit"))));
    }
    let positions = match unsafe { read_vertices_f64(fmt, vp, vl) } {
        Ok(v) => v,
        Err(e) => return packed(geometry(Err(e))),
    };
    let indices = unsafe { read_u32(ip, il) };
    let out = polygon_core::solid::display::smooth_triangle_list(&positions, &indices, cos_crease);
    let handle = mesh_analysis::store(mesh_analysis::AnalysisBuffers::SmoothTriangleList {
        positions: out.positions,
        normals: out.normals,
    });
    packed(geometry(encode(handle)))
}

/// Fill stride-6 vertex normals using area-weighted triangle normals.
/// # Safety
/// vp/vl (f32 stride-6 vertices) and ip/il (u32 indices) must reference live
/// caller-owned buffers; they are only read.
pub unsafe fn abi_fill_vertex_normals(vp: usize, vl: usize, ip: usize, il: usize) -> u64 {
    if vl > LIMIT / 4 || il > LIMIT / 4 || !vl.is_multiple_of(6) {
        return packed(geometry(Err(input("Mesh exceeds transport limit"))));
    }
    let mut vertices = unsafe { read_f32(vp, vl) };
    let indices = unsafe { read_u32(ip, il) };
    polygon_core::solid::display::fill_indexed_normals(&mut vertices, &indices);
    let handle = mesh_analysis::store(mesh_analysis::AnalysisBuffers::VertexNormals { vertices });
    packed(geometry(encode(handle)))
}

/// Expand an indexed mesh into flat-shaded stride-6 display vertices, sequential
/// triangle indices, and total surface area.
/// # Safety
/// vp/vl (vertices, format `fmt`) and ip/il (u32 indices) must reference live
/// caller-owned buffers; they are only read.
pub unsafe fn abi_expand_flat_triangles(
    vp: usize,
    vl: usize,
    ip: usize,
    il: usize,
    fmt: u32,
) -> u64 {
    if fmt > FMT_F64 || vl > vertex_limit(fmt, LIMIT) || il > LIMIT / 4 {
        return packed(geometry(Err(input("Mesh exceeds transport limit"))));
    }
    let positions = match unsafe { read_vertices_f64(fmt, vp, vl) } {
        Ok(v) => v,
        Err(e) => return packed(geometry(Err(e))),
    };
    let indices = unsafe { read_u32(ip, il) };
    let out = polygon_core::solid::display::expand_flat_triangles(&positions, &indices);
    let handle = mesh_analysis::store(mesh_analysis::AnalysisBuffers::ExpandedDisplayMesh {
        vertices: out.vertices,
        indices: out.indices,
        floats: vec![out.surface_area],
    });
    packed(geometry(encode(handle)))
}
