//! Plane geometry used by native curve/surface reduction.
use super::{Result, Surface, cross3, dot3, norm3, point3};

/// Planar degree-(1,1) chart with an exact bilinear parameter inversion.
pub(super) struct Plane {
    pub normal: [f64; 3],
    pub offset: f64,
    origin: [f64; 3],
    axis_u: [f64; 3],
    axis_v: [f64; 3],
    /// Dehomogenized corner positions in plane coordinates, ordered
    /// (0,0), (1,0), (0,1), (1,1) by the natural parameter order.
    corners: [[f64; 2]; 4],
    weights: [f64; 4],
    domain: [[f64; 2]; 2],
}

impl Plane {
    /// Invert the original bilinear (possibly rational) parameterization of a
    /// plane point. The point is projected onto the plane first, so a small
    /// residual of a candidate curve point is not turned into a fabricated UV.
    ///
    /// Returns `Ok(None)` when the projected point lies outside the natural
    /// parameter domain or when more than one interior parameter maps to it
    /// (a folded chart has no honest UV coordinate for that point).
    pub(super) fn invert_uv(&self, point: [f64; 3]) -> Result<Option<[f64; 2]>> {
        let d = [
            point[0] - self.origin[0],
            point[1] - self.origin[1],
            point[2] - self.origin[2],
        ];
        let q = [dot3(d, self.axis_u), dot3(d, self.axis_v)];
        Ok(solve_bilinear(self, q))
    }
}

/// Real roots of `a2*x^2 + a1*x + a0`, tolerating degenerate leading terms.
fn real_quadratic(a2: f64, a1: f64, a0: f64) -> Vec<f64> {
    let scale = a2.abs().max(a1.abs()).max(a0.abs());
    if !scale.is_finite() || scale == 0. {
        return Vec::new();
    }
    if a2.abs() <= 1e-12 * scale {
        if a1.abs() <= 1e-12 * scale {
            return Vec::new();
        }
        return vec![-a0 / a1];
    }
    let discriminant = a1 * a1 - 4. * a2 * a0;
    if !discriminant.is_finite() || discriminant < 0. {
        return Vec::new();
    }
    if discriminant == 0. {
        return vec![-a1 / (2. * a2)];
    }
    let root = discriminant.sqrt();
    // Numerically stable pairing, avoiding catastrophic cancellation.
    let q = -0.5 * (a1 + a1.signum() * root);
    let mut roots = vec![q / a2];
    if q != 0. {
        roots.push(a0 / q);
    }
    roots
}

fn corner_scale(plane: &Plane, q: [f64; 2]) -> f64 {
    let mut scale = 1. + q[0].abs().max(q[1].abs());
    for corner in &plane.corners {
        scale = scale.max(corner[0].abs()).max(corner[1].abs());
    }
    scale
}

fn inside(plane: &Plane, uv: [f64; 2]) -> bool {
    let span_u = plane.domain[0][1] - plane.domain[0][0];
    let span_v = plane.domain[1][1] - plane.domain[1][0];
    let eps_u = 1e-12 * span_u.abs().max(1.);
    let eps_v = 1e-12 * span_v.abs().max(1.);
    uv[0] >= plane.domain[0][0] - eps_u
        && uv[0] <= plane.domain[0][1] + eps_u
        && uv[1] >= plane.domain[1][0] - eps_v
        && uv[1] <= plane.domain[1][1] + eps_v
}

/// Solve `A + u*B + v*C + u*v*D = 0` in the two plane coordinates.
fn solve_bilinear(plane: &Plane, q: [f64; 2]) -> Option<[f64; 2]> {
    let [w00, w10, w01, w11] = plane.weights;
    let mut a = [0.; 2];
    let mut b = [0.; 2];
    let mut c = [0.; 2];
    let mut d = [0.; 2];
    for k in 0..2 {
        let s = |corner: [f64; 2]| corner[k] - q[k];
        let s00 = s(plane.corners[0]);
        let s10 = s(plane.corners[1]);
        let s01 = s(plane.corners[2]);
        let s11 = s(plane.corners[3]);
        a[k] = w00 * s00;
        b[k] = w10 * s10 - a[k];
        c[k] = w01 * s01 - a[k];
        d[k] = w11 * s11 - b[k] - c[k] - a[k];
    }
    // Eliminate `v` from the scalar equation with the strongest denominator.
    let k = if c[0].abs() + d[0].abs() >= c[1].abs() + d[1].abs() {
        0
    } else {
        1
    };
    let j = 1 - k;
    let a2 = b[j] * d[k] - b[k] * d[j];
    let a1 = a[j] * d[k] + b[j] * c[k] - a[k] * d[j] - b[k] * c[j];
    let a0 = a[j] * c[k] - a[k] * c[j];
    let scale = corner_scale(plane, q);
    let tolerance = 1e-9 * scale;
    let mut solution: Option<[f64; 2]> = None;
    for u in real_quadratic(a2, a1, a0) {
        if !u.is_finite() {
            continue;
        }
        let denominator = c[k] + u * d[k];
        let other_denominator = c[j] + u * d[j];
        let v = if denominator.abs() > 1e-12 * scale {
            -(a[k] + u * b[k]) / denominator
        } else if other_denominator.abs() > 1e-12 * scale {
            -(a[j] + u * b[j]) / other_denominator
        } else {
            continue;
        };
        if !v.is_finite() {
            continue;
        }
        let candidate = [
            u.clamp(plane.domain[0][0], plane.domain[0][1]),
            v.clamp(plane.domain[1][0], plane.domain[1][1]),
        ];
        if !inside(plane, [u, v]) {
            continue;
        }
        // Recompute both homogeneous residuals at the candidate.
        let residual = (0..2)
            .map(|axis| {
                a[axis]
                    + candidate[0] * b[axis]
                    + candidate[1] * c[axis]
                    + candidate[0] * candidate[1] * d[axis]
            })
            .fold(0., f64::max);
        if !residual.is_finite() || residual > tolerance {
            continue;
        }
        if let Some(previous) = solution {
            let distance = (previous[0] - candidate[0]).abs() + (previous[1] - candidate[1]).abs();
            if distance <= 1e-9 {
                continue;
            }
            // More than one interior parameter maps to this plane point.
            return None;
        }
        solution = Some(candidate);
    }
    solution
}

pub(super) fn plane_of(surface: &Surface) -> Result<Option<Plane>> {
    // Bilinear degree-(1,1) charts are planar exactly when their four
    // dehomogenized corners are coplanar; positive weights keep the rational
    // image inside that corner quadrilateral.
    if surface.degree_u != 1 || surface.degree_v != 1 {
        return Ok(None);
    }
    let corners = [
        &surface.control_points[0][0],
        &surface.control_points[0][1],
        &surface.control_points[1][0],
        &surface.control_points[1][1],
    ];
    let o = point3(corners[0])?;
    let a = [
        corners[1][0] - o[0],
        corners[1][1] - o[1],
        corners[1][2] - o[2],
    ];
    let b = [
        corners[2][0] - o[0],
        corners[2][1] - o[1],
        corners[2][2] - o[2],
    ];
    let n = cross3(a, b);
    let nn = norm3(n);
    if !nn.is_finite() || nn <= 0. {
        return Ok(None);
    }
    let normal = n.map(|x| x / nn);
    let offset = dot3(normal, o);
    // All surface corners must lie on the plane.
    for corner in &corners {
        let p = point3(corner)?;
        if (dot3(normal, p) - offset).abs() > 1e-12 {
            return Ok(None);
        }
    }
    let axis_u = a.map(|x| x / norm3(a));
    let axis_v = cross3(normal, axis_u);
    let project = |corner: &[f64]| -> [f64; 2] {
        let d = [corner[0] - o[0], corner[1] - o[1], corner[2] - o[2]];
        [dot3(d, axis_u), dot3(d, axis_v)]
    };
    // Natural (u, v) order: (0,0), (1,0), (0,1), (1,1).
    let corners2d = [
        [0., 0.],
        project(corners[2]),
        project(corners[1]),
        project(corners[3]),
    ];
    Ok(Some(Plane {
        normal,
        offset,
        origin: o,
        axis_u,
        axis_v,
        corners: corners2d,
        weights: [
            surface.weights[0][0],
            surface.weights[1][0],
            surface.weights[0][1],
            surface.weights[1][1],
        ],
        domain: [
            [
                surface.knots_u[surface.degree_u],
                surface.knots_u[surface.control_points.len()],
            ],
            [
                surface.knots_v[surface.degree_v],
                surface.knots_v[surface.control_points[0].len()],
            ],
        ],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(weights: [[f64; 2]; 2], trapezoid: Option<f64>) -> Surface {
        let c11 = [trapezoid.unwrap_or(1.), 1., 0.];
        Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: vec![
                vec![vec![0., 0., 0.], vec![0., 1., 0.]],
                vec![vec![1., 0., 0.], c11.to_vec()],
            ],
            weights: vec![vec![weights[0][0], weights[0][1]], vec![weights[1][0], weights[1][1]]],
            periodic_u: false,
            periodic_v: false,
        }
    }

    fn roundtrip(surface: &Surface) -> f64 {
        let plane = plane_of(surface).unwrap().unwrap();
        let mut worst: f64 = 0.;
        for i in 1..=7 {
            for j in 1..=7 {
                let u = i as f64 / 8.;
                let v = j as f64 / 8.;
                let point = surface.evaluate(u, v).unwrap().point;
                let uv = plane.invert_uv(point).unwrap().unwrap();
                worst = worst.max((uv[0] - u).abs()).max((uv[1] - v).abs());
            }
        }
        worst
    }

    #[test]
    fn affine_bilinear_inversion_is_exact() {
        let surface = plane([[1., 1.], [1., 1.]], None);
        assert!(roundtrip(&surface) < 1e-12);
    }

    #[test]
    fn rational_bilinear_inversion_is_exact() {
        let surface = plane([[1., 2.], [3., 6.]], None);
        assert!(roundtrip(&surface) < 1e-12);
    }

    #[test]
    fn non_parallelogram_bilinear_inversion_is_exact() {
        let surface = plane([[1., 1.], [1., 1.]], Some(0.5));
        assert!(roundtrip(&surface) < 1e-12);
        let surface = plane([[1., 2.], [3., 6.]], Some(0.5));
        assert!(roundtrip(&surface) < 1e-12);
    }

    #[test]
    fn points_outside_the_panel_have_no_parameters() {
        let surface = plane([[1., 2.], [3., 6.]], None);
        let plane = plane_of(&surface).unwrap().unwrap();
        assert!(plane.invert_uv([2., 0.5, 0.]).unwrap().is_none());
        assert!(plane.invert_uv([0.5, 2., 0.]).unwrap().is_none());
    }
}
