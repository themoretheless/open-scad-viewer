//! Untrimmed tensor meshes have exactly two triangles per grid rectangle
//! before welding. The trim clipper keeps its centre fan for cells with
//! extra vertices at intersections or T-junctions.
use super::*;

/// Build a full-domain tensor grid without trim clipping. All forced
/// parameter lines remain present even when they miss the requested grid.
pub fn tessellate_tensor(
    surface: &impl ParametricSurface,
    segments: [usize; 2],
    budget: usize,
) -> Result<BuiltMesh> {
    let domain = surface.domain();
    let breaks = surface.split_parameters();
    let count = untrimmed_cells(domain, &breaks, segments)?;
    check(
        (1..=MAX_TRIANGLES).contains(&budget) && count <= budget / 2,
        "Knot-aware patch tessellation exceeds triangle budget",
    )?;
    let [u, v] = breaks;
    let us = grid::subdivide(segments[0], domain[0], domain[1] - domain[0], u)?;
    let vs = grid::subdivide(segments[1], domain[2], domain[3] - domain[2], v)?;
    let mut uv = Vec::with_capacity(us.len() * vs.len() * 2);
    let mut indices = Vec::with_capacity(count * 6);
    let width = vs.len();
    for (i, &u) in us.iter().enumerate() {
        for (j, &v) in vs.iter().enumerate() {
            uv.extend([u, v]);
            if i + 1 < us.len() && j + 1 < vs.len() {
                let a = i * width + j;
                let b = a + width;
                indices.extend([a, b, b + 1, a, b + 1, a + 1]);
            }
        }
    }
    finish(surface, uv, indices, false, 1.)
}

pub(super) fn finish(
    surface: &impl ParametricSurface,
    uv: Vec<f64>,
    indices: Vec<usize>,
    trimmed: bool,
    normalized_area: f64,
) -> Result<BuiltMesh> {
    let domain = surface.domain();
    let su = domain[1] - domain[0];
    let sv = domain[3] - domain[2];
    let evaluate = |u: f64, v: f64| surface.point(domain[0] + u * su, domain[2] + v * sv);
    let mut positions = Vec::new();
    for p in uv.as_chunks::<2>().0 {
        positions.extend(evaluate(p[0], p[1])?);
    }
    let mut deviation = 0_f64;
    for t in indices.as_chunks::<3>().0 {
        let actual = evaluate(
            t.iter().map(|i| uv[2 * i]).sum::<f64>() / 3.,
            t.iter().map(|i| uv[2 * i + 1]).sum::<f64>() / 3.,
        )?;
        let delta: [f64; 3] = std::array::from_fn(|a| {
            actual[a] - t.iter().map(|i| positions[3 * i + a]).sum::<f64>() / 3.
        });
        deviation = deviation.max(norm(delta));
    }
    let mut mesh = Mesh {
        positions,
        indices,
        uv: Some(uv),
    };
    mesh.validate()?;
    let boundary = if trimmed {
        Boundary::default()
    } else {
        surface.boundary()
    };
    weld(&mut mesh, &boundary)?;
    let mut report = mesh.inspect()?;
    if report.closed && report.signed_volume_mm3 < 0. {
        mesh.reverse_winding();
        report = mesh.inspect()?;
    }
    for (i, value) in mesh.uv.as_mut().unwrap().iter_mut().enumerate() {
        *value = if i % 2 == 0 {
            domain[0] + *value * su
        } else {
            domain[2] + *value * sv
        };
    }
    report.construction = Construction::SampledSurface;
    report.uv_area = Some(normalized_area * su * sv);
    report.sampled_deviation_mm = Some(deviation);
    report.parameter_seams_welded = Some(boundary.seams);
    report.collapsed_boundary_count =
        Some(boundary.collapsed.iter().filter(|p| p.is_some()).count());
    Ok(BuiltMesh { mesh, report })
}
