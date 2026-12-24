use super::*;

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
                import::RawMesh { positions, indices, colors: Vec::new() }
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
                colors: mesh.colors,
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
