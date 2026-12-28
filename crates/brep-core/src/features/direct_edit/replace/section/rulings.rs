//! Surfaces ruled through one point and the projection along their rulings.
use super::*;

/// The point common to all rulings of a surface, in homogeneous coordinates (a
/// direction for a cylinder), and the axis the rulings run along.
pub(super) fn center(surface: &Surface) -> Option<([f64; 4], usize)> {
    let swapped;
    let (rows, axis) = if surface.degree_v == 1 && surface.control_points[0].len() == 2 {
        (surface, 1)
    } else if surface.degree_u == 1 && surface.control_points.len() == 2 {
        swapped = nurbs_core::surface_edit::transpose(surface).ok()?;
        (&swapped, 0)
    } else {
        return None;
    };
    let rulings: Vec<[V3; 2]> = rows
        .control_points
        .iter()
        .map(|r| [at(&r[0]), at(&r[1])])
        .collect();
    let ratio = rows.weights[0][1] / rows.weights[0][0];
    if rows
        .weights
        .iter()
        .any(|w| (w[1] / w[0] - ratio).abs() > 1e-12 * ratio)
    {
        return None;
    }
    let origin = rulings[0];
    let far = rulings
        .iter()
        .max_by(|a, b| dist(a[0], origin[0]).total_cmp(&dist(b[0], origin[0])))?;
    let base = sub(far[0], origin[0]);
    if norm(base) <= 0. {
        return None;
    }
    let k = dot(sub(far[1], origin[1]), base) / dot(base, base);
    let size = norm(base).max(dist(origin[0], origin[1]));
    let like =
        |r: &[V3; 2]| dist(sub(r[1], origin[1]), mul(sub(r[0], origin[0]), k)) <= 1e-10 * size;
    if !rulings.iter().all(like) {
        return None;
    }
    if (k - 1.).abs() <= 1e-10 {
        let [x, y, z] = sub(origin[1], origin[0]);
        return Some(([x, y, z, 0.], axis));
    }
    let [x, y, z] = mul(sub(origin[1], mul(origin[0], k)), 1. / (1. - k));
    Some(([x, y, z, 1.], axis))
}

/// Move every point of a curve to a plane along the line through `center`.
pub(super) fn image(curve: &Curve, plane: PlaneEq, center: [f64; 4]) -> Option<Curve> {
    let o = at(&center);
    let level = |p: V3, w: f64| dot(plane.normal, p) - plane.offset * w;
    let height = level(o, center[3]);
    if height.abs() <= 1e-9 * norm(o).max(1e-300) {
        return None;
    }
    let mut out = curve.clone();
    for (p, w) in out.control_points.iter_mut().zip(&mut out.weights) {
        let x = mul(at(p), *w);
        let by = level(x, *w) / height;
        let weight = *w - by * center[3];
        if !weight.is_finite() || weight <= 0. {
            return None;
        }
        *p = mul(sub(x, mul(o, by)), 1. / weight).to_vec();
        *w = weight;
    }
    out.validate().ok()?;
    Some(out)
}
