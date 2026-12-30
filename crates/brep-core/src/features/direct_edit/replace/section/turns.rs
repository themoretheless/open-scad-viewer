//! Surfaces continued past their ends, and the seams of closed ones.
use super::*;
use nurbs_core::curve_extension::{Continuity, End};
use nurbs_core::editing::surface_extension::extend_surface_to_parameter;
pub(super) use nurbs_core::surface::Axis as SurfaceAxis;

/// Continue a surface to the given parameters; what is inside stays as it is.
pub(crate) fn widen(surface: &Surface, axis: usize, reach: Uv) -> Result<Surface> {
    let mut out = surface.clone();
    let clock = domains(surface)[axis];
    let direction = [SurfaceAxis::U, SurfaceAxis::V][axis];
    for (end, target, outside) in [
        (End::Start, reach[0], reach[0] < clock[0]),
        (End::Stop, reach[1], reach[1] > clock[1]),
    ] {
        if outside {
            let report = extend_surface_to_parameter(&out, direction, end, target, Continuity::C2)?;
            out = report.surface;
        }
    }
    Ok(out)
}

pub(crate) fn closed(s: &Surface) -> [bool; 2] {
    let rows = &s.control_points;
    let near = |p: &[f64], q: &[f64]| dist(at(p), at(q)) <= 1e-9;
    let turn_u = rows[0]
        .iter()
        .zip(&rows[rows.len() - 1])
        .all(|(p, q)| near(p, q));
    let turn_v = rows.iter().all(|r| near(&r[0], &r[r.len() - 1]));
    [s.periodic_u || turn_u, s.periodic_v || turn_v]
}

/// A closed surface with its seam moved to `cut`.
fn reseam(surface: &Surface, axis: usize, cut: f64) -> Result<Surface> {
    surface.edit_axis([SurfaceAxis::U, SurfaceAxis::V][axis], |c| {
        let [a, b] = c.domain();
        let (mut first, second) = (c.trim(cut, b)?, c.trim(a, cut)?);
        let joint = second.weights[0] / first.weights[first.weights.len() - 1];
        if (joint - 1.).abs() > 1e-12 {
            return Err(refused(
                "The seam of the new surface cannot be moved off the face",
            ));
        }
        first.knots.pop();
        first
            .knots
            .extend(second.knots[c.degree + 1..].iter().map(|k| k - a + b));
        first
            .control_points
            .extend(second.control_points.into_iter().skip(1));
        first.weights.extend(second.weights.into_iter().skip(1));
        Ok(first)
    })
}

/// A closed surface that goes on for half a turn past both of its ends.
pub(crate) fn unrolled(surface: &Surface, axis: usize) -> Result<Surface> {
    surface.edit_axis([SurfaceAxis::U, SurfaceAxis::V][axis], |c| {
        let [a, b] = c.domain();
        let turn = b - a;
        let middle = a.midpoint(b);
        let mut out = c.trim(middle, b)?;
        out.knots.iter_mut().for_each(|k| *k -= turn);
        for (part, by) in [(c.trim(a, b)?, 0.), (c.trim(a, middle)?, turn)] {
            let joint = part.weights[0] / out.weights[out.weights.len() - 1];
            if (joint - 1.).abs() > 1e-12 {
                return Err(refused("The seam of a face cannot be crossed"));
            }
            out.knots.pop();
            out.knots
                .extend(part.knots[c.degree + 1..].iter().map(|k| k + by));
            out.control_points
                .extend(part.control_points.into_iter().skip(1));
            out.weights.extend(part.weights.into_iter().skip(1));
        }
        Ok(out)
    })
}

/// Turn a closed surface so that its seam is as far as possible from the
/// points a face will pass near.
pub(crate) fn seam_away(surface: &Surface, points: &[V3]) -> Result<Surface> {
    let mut out = surface.clone();
    for axis in 0..2 {
        if !closed(&out)[axis] || out.periodic_u || out.periodic_v {
            continue;
        }
        let carrier = Carrier::new(&out)?;
        let [a, b] = domains(&out)[axis];
        let mut used: Vec<f64> = points
            .iter()
            .map(|&p| carrier.near(p).map(|uv| uv[axis]))
            .collect::<Result<_>>()?;
        used.sort_by(f64::total_cmp);
        let Some(&first) = used.first() else { continue };
        let last = used[used.len() - 1];
        let (mut gap, mut cut) = (first + (b - a) - last, None);
        for w in used.windows(2) {
            if w[1] - w[0] > gap {
                (gap, cut) = (w[1] - w[0], Some(w[0].midpoint(w[1])));
            }
        }
        if let Some(cut) = cut {
            out = reseam(&out, axis, cut)?;
        }
    }
    Ok(out)
}
