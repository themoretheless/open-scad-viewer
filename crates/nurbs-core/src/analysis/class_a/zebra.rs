//! Edges of the zebra stripes: a reflection seen from one direction, so they follow a surface while it is edited.
use super::{seams::normal_curvature, *};

/// Lines where the reflected view passes from one stripe to the next. `across` is the direction the stripes
/// follow one another in. A step of a line at a seam means a jump of the normal, a kink a jump of the curvature.
pub fn zebra_lines(
    surface: &Surface,
    view: [f64; 3],
    across: [f64; 3],
    stripes: usize,
    grid: [usize; 2],
    limits: &Limits,
) -> Result<Vec<Vec<[f64; 3]>>> {
    check((2..=64).contains(&stripes), "Zebra needs 2 to 64 stripes")?;
    let (view, across) = (direction(view)?, direction(across)?);
    let parts = stripes as f64;
    let field = Field::sample(
        surface,
        grid[0],
        grid[1],
        0.,
        |at| {
            let turned = dot(reflect(view, at.unit_normal()?), across);
            Some(turned.clamp(-1., 1.).acos() / std::f64::consts::PI * parts)
        },
        limits,
    )?;
    let (du, dv) = surface_domains(surface);
    let cell = ((du[1] - du[0]) / grid[0] as f64).hypot((dv[1] - dv[0]) / grid[1] as f64);
    let mut lines = vec![];
    // Half-integer levels stay clear of a flat face seen straight on.
    for level in 0..stripes {
        let segments = field.marching_segments(level as f64 + 0.5, limits)?;
        for line in chain_segments(segments, 1e-6 * cell, limits)? {
            lines.push(line.iter().map(|uv| surface.evaluate(uv[0], uv[1]).map(|at| at.point)).collect::<Result<Vec<_>>>()?);
        }
    }
    Ok(lines)
}

/// How two surfaces meet along a common edge.
#[derive(Clone, Debug)]
pub struct SeamMatch {
    pub max_gap: f64,
    /// Largest angle between the tangent planes in radians, whichever way the surfaces are turned.
    pub max_angle: f64,
    /// Largest difference of the curvatures across the seam.
    pub max_step: f64,
    /// The same as a part of the larger of the two curvatures.
    pub max_part: f64,
    pub points: Vec<[f64; 3]>,
}

/// Compares two edges point by point. `reverse` runs the second one from its end.
pub fn seam_match(a: (&Surface, SeamEdge), b: (&Surface, SeamEdge), reverse: bool, samples: usize) -> Result<SeamMatch> {
    check((2..=1025).contains(&samples), "A seam needs 2 to 1025 samples")?;
    let mut found = SeamMatch { max_gap: 0., max_angle: 0., max_step: 0., max_part: 0., points: vec![] };
    for k in 0..samples {
        let t = k as f64 / (samples - 1) as f64;
        let (p, way) = edge_place(a.0, a.1, t)?;
        let (q, _) = edge_place(b.0, b.1, if reverse { 1. - t } else { t })?;
        found.points.push(p.point);
        found.max_gap = found.max_gap.max(norm(sub(p.point, q.point)));
        // At a pole there is no tangent plane to compare.
        let (Some(np), Some(nq), Some(way)) = (p.unit_normal(), q.unit_normal(), way) else { continue };
        let side = if dot(np, nq) < 0. { -1. } else { 1. };
        found.max_angle = found.max_angle.max(norm(cross(np, nq)).atan2(dot(np, nq).abs()));
        let (Some(da), Some(db)) = (unit(cross(np, way)), unit(cross(nq, way))) else { continue };
        if let (Some(ka), Some(kb)) = (normal_curvature(&p, da), normal_curvature(&q, db)) {
            let step = (ka - side * kb).abs();
            found.max_step = found.max_step.max(step);
            found.max_part = found.max_part.max(step / ka.abs().max(kb.abs()).max(1e-12));
        }
    }
    Ok(found)
}

/// A place of an edge and the unit direction along it.
pub fn edge_place(surface: &Surface, edge: SeamEdge, t: f64) -> Result<(Evaluation, Option<[f64; 3]>)> {
    let (part, way) = edge.point(t);
    let (du, dv) = surface_domains(surface);
    let at = surface.evaluate(du[0] + (du[1] - du[0]) * part[0], dv[0] + (dv[1] - dv[0]) * part[1])?;
    let along = at.first_derivatives().and_then(|(u, v)| unit(std::array::from_fn(|k| u[k] * way[0] + v[k] * way[1])));
    Ok((at, along))
}
