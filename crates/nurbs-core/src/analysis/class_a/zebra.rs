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

/// Knots of a seam looked at beside the even places.
const MAX_KNOTS: usize = 1024;

/// Gap, angle in radians, step of the curvature and its part at one place of a seam.
pub type Place = [f64; 4];

/// Compares two surfaces at two places next to each other. `way` runs along the seam. `turned` says whether the
/// normals of the surfaces look to opposite sides of the material; without it the smaller angle counts.
pub fn surfaces_match(p: &Evaluation, q: &Evaluation, way: Option<[f64; 3]>, turned: Option<bool>) -> Place {
    let mut found = [norm(sub(p.point, q.point)), 0., 0., 0.];
    // At a pole there is no tangent plane to compare.
    if let (Some(np), Some(nq), Some(way)) = (p.unit_normal(), q.unit_normal(), way) {
        let side = if turned.unwrap_or(dot(np, nq) < 0.) { -1. } else { 1. };
        found[1] = norm(cross(np, nq)).atan2(side * dot(np, nq));
        if let (Some(da), Some(db)) = (unit(cross(np, way)), unit(cross(nq, way)))
            && let (Some(ka), Some(kb)) = (normal_curvature(p, da), normal_curvature(q, db))
        {
            found[2] = (ka - side * kb).abs();
            found[3] = found[2] / ka.abs().max(kb.abs()).max(1e-12);
        }
    }
    found
}

/// The point of an edge next to `p`, sought from the parameter `t`: the two edges may run at different speeds.
fn beside(surface: &Surface, edge: SeamEdge, p: [f64; 3], mut t: f64) -> Result<Evaluation> {
    let (du, dv) = surface_domains(surface);
    let (mut at, _) = edge_place(surface, edge, t)?;
    for _ in 0..8 {
        let way = edge.point(t).1;
        let Some((u, v)) = at.first_derivatives() else { break };
        let speed: [f64; 3] = std::array::from_fn(|k| u[k] * way[0] * (du[1] - du[0]) + v[k] * way[1] * (dv[1] - dv[0]));
        let size = dot(speed, speed);
        let mut step = if size > 1e-24 { dot(sub(p, at.point), speed) / size } else { 0. };
        let mut better = None;
        for _ in 0..6 {
            let next = (t + step).clamp(0., 1.);
            if (next - t).abs() < 1e-12 {
                break;
            }
            let there = edge_place(surface, edge, next)?.0;
            if norm(sub(p, there.point)) < norm(sub(p, at.point)) {
                better = Some((next, there));
                break;
            }
            step /= 2.;
        }
        let Some(better) = better else { break };
        (t, at) = better;
    }
    Ok(at)
}

fn seam_place(a: (&Surface, SeamEdge), b: (&Surface, SeamEdge), reverse: bool, t: f64) -> Result<([f64; 3], Place)> {
    let (p, way) = edge_place(a.0, a.1, t)?;
    let q = beside(b.0, b.1, p.point, if reverse { 1. - t } else { t })?;
    Ok((p.point, surfaces_match(&p, &q, way, None)))
}

/// The inner knots along an edge as parts of its length in the parameters.
fn edge_knots(surface: &Surface, edge: SeamEdge) -> Vec<f64> {
    let (du, dv) = surface_domains(surface);
    let ([low, high], knots) = if edge.point(0.5).1[0] == 0. { (dv, &surface.knots_v) } else { (du, &surface.knots_u) };
    let mut parts: Vec<f64> = knots.iter().map(|k| (k - low) / (high - low)).filter(|t| *t > 0. && *t < 1.).collect();
    parts.dedup();
    parts
}

/// Compares two edges at `samples` places and at the knots of both, between which they are smooth, and then looks closer around the worst of them, so that a
/// narrow peak between two places is not lost. `reverse` runs the second one from its end.
pub fn seam_match(a: (&Surface, SeamEdge), b: (&Surface, SeamEdge), reverse: bool, samples: usize) -> Result<SeamMatch> {
    check((2..=1025).contains(&samples), "A seam needs 2 to 1025 samples")?;
    let step = 1. / (samples - 1) as f64;
    let mut points = vec![];
    let mut places = vec![];
    let turned = |t: f64| if reverse { 1. - t } else { t };
    let knots = edge_knots(a.0, a.1).into_iter().chain(edge_knots(b.0, b.1).into_iter().map(turned));
    let even = (0..samples).map(|k| k as f64 * step);
    for (k, t) in even.chain(knots.take(MAX_KNOTS)).enumerate() {
        let (point, found) = seam_place(a, b, reverse, t)?;
        if k < samples {
            points.push(point);
        }
        places.push((t, found));
    }
    let mut worst = [0_f64; 4];
    for (kind, worst) in worst.iter_mut().enumerate() {
        let Some((top, found)) = places.iter().max_by(|a, b| a.1[kind].total_cmp(&b.1[kind])) else { continue };
        *worst = found[kind];
        let (mut t, mut reach) = (*top, step);
        for _ in 0..16 {
            reach /= 2.;
            for next in [t - reach, t + reach] {
                if (0. ..=1.).contains(&next) {
                    let value = seam_place(a, b, reverse, next)?.1[kind];
                    if value > *worst {
                        (*worst, t) = (value, next);
                    }
                }
            }
        }
    }
    let [max_gap, max_angle, max_step, max_part] = worst;
    Ok(SeamMatch { max_gap, max_angle, max_step, max_part, points })
}

/// A place of an edge and the unit direction along it.
pub fn edge_place(surface: &Surface, edge: SeamEdge, t: f64) -> Result<(Evaluation, Option<[f64; 3]>)> {
    let (part, way) = edge.point(t);
    let (du, dv) = surface_domains(surface);
    let at = surface.evaluate(du[0] + (du[1] - du[0]) * part[0], dv[0] + (dv[1] - dv[0]) * part[1])?;
    let along = at.first_derivatives().and_then(|(u, v)| unit(std::array::from_fn(|k| u[k] * way[0] + v[k] * way[1])));
    Ok((at, along))
}
