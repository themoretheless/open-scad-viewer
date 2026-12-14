//! Plane sections of finite cylinders, cones and torus parallels in retained charts.
//! A quadratic world span need not have a quadratic pcurve. On one quadrant,
//! tan(theta/2) = Y / (R + X) and the inverse rational quarter-circle chart
//! is u = Y / (w (R+X) + (1-w) Y), w = cos(pi/4). Height is also a ratio of
//! quadratics, since R is affine in height. The common denominator gives a
//! degree-four rational UV arc. Every arc keeps the original world clock.
//!
//! Computed roots and chart selection only propose intervals. A continuous
//! comparison with the original B-spline must accept every interval before
//! any part of the lift is returned.
use super::*;
use crate::{
    Model,
    intersections::{CanonicalCone, CanonicalCylinder},
};
use nurbs_core::curve_surface_agreement::{Status, verify_parameter_correspondence};

pub(super) struct Wall<'a> {
    model: &'a Model,
    sides: [usize; 4],
    origin: [f64; 3],
    axis: [f64; 3],
    axes: [[f64; 3]; 2],
    height: f64,
    fixed_v: Option<f64>,
    radii: [f64; 2],
    remaining: usize,
    tolerance: f64,
    depth: usize,
}

// Coefficients of W times local x, local y, radius, v and 1, respectively.
type Pole = [f64; 5];

fn polar([a, b, c]: &[Pole; 3], s: f64, t: f64) -> Pole {
    let blend = |x: f64, y: f64, u: f64| (1. - u) * x + u * y;
    std::array::from_fn(|i| blend(blend(a[i], b[i], s), blend(b[i], c[i], s), t))
}

fn restrict(p: &[Pole; 3], a: f64, b: f64) -> [Pole; 3] {
    [polar(p, a, a), polar(p, a, b), polar(p, b, b)]
}

/// Intersections with the local ring axes partition the curve into charts.
/// Retain both roots when the same seam is reached twice in one span.
fn seams(out: &mut Vec<f64>, [x, y, z]: [f64; 3]) {
    let a = (x - y) + (z - y);
    let b = y - x;
    let d = b * b - a * x;
    if d < 0. {
        return;
    }
    let q = -b - d.sqrt().copysign(b);
    for t in [q / a, x / q] {
        if (0.0..1.).contains(&t) {
            out.push(t);
        }
    }
}
fn window(p: &[Pole; 3], lo: f64, hi: f64) -> Vec<f64> {
    let mut splits = vec![0., 1.];
    for i in 0..2 {
        seams(&mut splits, p.map(|cp| cp[i]));
    }
    splits.sort_by(f64::total_cmp);
    let mut out = vec![lo];
    for t in splits {
        let x = lo + (hi - lo) * t;
        let margin = 64. * f64::EPSILON * (hi - lo);
        if x > out[out.len() - 1] + margin && x < hi - margin {
            out.push(x);
        }
    }
    out.push(hi);
    out
}

fn product(a: [f64; 3], b: [f64; 3]) -> [f64; 5] {
    [
        a[0] * b[0],
        (a[0] * b[1] + a[1] * b[0]) * 0.5,
        (a[0] * b[2] + 4. * a[1] * b[1] + a[2] * b[0]) / 6.,
        (a[1] * b[2] + a[2] * b[1]) * 0.5,
        a[2] * b[2],
    ]
}

fn project(p: [Pole; 3], domain: [f64; 2]) -> Option<(usize, Curve)> {
    let [x, y, ..] = polar(&p, 0.5, 0.5);
    let quadrant = match (x >= 0., y >= 0.) {
        (true, true) => 0,
        (false, true) => 1,
        (false, false) => 2,
        (true, false) => 3,
    };
    let oriented = p.map(|[x, y, r, v, w]| {
        let (x, y) = match quadrant {
            0 => (x, y),
            1 => (y, -x),
            2 => (-x, -y),
            _ => (-y, x),
        };
        let k = std::f64::consts::FRAC_1_SQRT_2;
        [y, k * (r + x) + (1. - k) * y, v, w]
    });
    let [u, d, v, w] = [0, 1, 2, 3].map(|i| oriented.map(|cp| cp[i]));
    let weights = product(d, w);
    if weights.iter().any(|x| !x.is_finite() || *x <= 0.) {
        return None;
    }
    let a = product(u, w);
    let b = product(v, d);
    let mut points = Vec::with_capacity(5);
    for i in 0..5 {
        // Clip only numerical endpoint drift. A substantial overshoot
        // requests subdivision instead of projecting a whole control hull.
        let xy = [a[i] / weights[i], b[i] / weights[i]];
        if xy.iter().any(|x| !(-1e-8..=1. + 1e-8).contains(x)) {
            return None;
        }
        points.push(xy.map(|x| x.clamp(0., 1.)).to_vec());
    }
    Some((
        quadrant,
        Curve {
            degree: 4,
            periodic: false,
            control_points: points,
            weights: weights.to_vec(),
            knots: domain.into_iter().flat_map(|t| [t; 5]).collect(),
        },
    ))
}

impl<'a> Wall<'a> {
    pub fn cone(model: &'a Model, c: &CanonicalCone, o: Options) -> Self {
        Self {
            model,
            sides: c.sides,
            origin: c.bottom,
            axis: c.axis,
            axes: c.frame,
            height: c.height,
            fixed_v: None,
            radii: [c.r_bottom, c.r_top],
            remaining: o.max_boxes.saturating_sub(1),
            tolerance: o.distance_tolerance,
            depth: o.max_depth.min(8),
        }
    }
    pub fn cylinder(model: &'a Model, c: &CanonicalCylinder, o: Options) -> Self {
        Self {
            model,
            sides: c.sides,
            origin: sub(c.center, c.axis.map(|x| x * c.half_height)),
            axis: c.axis,
            axes: c.frame,
            height: c.half_height * 2.,
            fixed_v: None,
            radii: [c.radius; 2],
            remaining: o.max_boxes.saturating_sub(1),
            tolerance: o.distance_tolerance,
            depth: o.max_depth.min(8),
        }
    }
    pub fn ring(
        model: &'a Model,
        t: &crate::intersections::CanonicalTorus,
        row: usize,
        o: Options,
        visited: usize,
    ) -> Self {
        Self {
            model,
            sides: t.patches[row],
            origin: t.center,
            axis: t.axis,
            axes: t.frame,
            height: t.minor,
            fixed_v: Some(0.),
            radii: [t.major; 2],
            remaining: o.max_boxes.saturating_sub(visited),
            tolerance: o.distance_tolerance,
            depth: o.max_depth.min(8),
        }
    }
    fn pole(&self, p: &[f64], weight: f64) -> Pole {
        let rel = sub(point3(p), self.origin);
        let v = self
            .fixed_v
            .unwrap_or_else(|| dot(rel, self.axis) / self.height);
        let r = (1. - v) * self.radii[0] + v * self.radii[1];
        [dot(rel, self.axes[0]), dot(rel, self.axes[1]), r, v, 1.].map(|x| x * weight)
    }
    pub fn lift(&mut self, c: &Curve, visited: &mut usize) -> Option<Vec<CylinderPatchCurve>> {
        let before = self.remaining;
        let result = self.lift_complete(c);
        *visited += before - self.remaining;
        result
    }
    fn lift_complete(&mut self, c: &Curve) -> Option<Vec<CylinderPatchCurve>> {
        if c.degree != 2 || c.control_points.len() % 2 == 0 || c.validate().is_err() {
            return None;
        }
        let mut out = Vec::new();
        let mut cursor = c.domain()[0];
        for i in (0..c.control_points.len() - 1).step_by(2) {
            let (a, b) = (c.knots[i + 2], c.knots[i + 3]);
            if a != cursor || a >= b || c.knots[i + 1] != a || c.knots[i + 4] != b {
                return None;
            }
            let h = std::array::from_fn(|j| self.pole(&c.control_points[i + j], c.weights[i + j]));
            for pair in window(&h, a, b).windows(2) {
                let domain = [pair[0], pair[1]];
                let [lo, hi] = domain.map(|t| (t - a) / (b - a));
                self.piece(c, restrict(&h, lo, hi), domain, self.depth, &mut out)?;
            }
            cursor = b;
        }
        (cursor == c.domain()[1] && !out.is_empty()).then_some(out)
    }
    fn piece(
        &mut self,
        c: &Curve,
        p: [Pole; 3],
        domain: [f64; 2],
        depth: usize,
        out: &mut Vec<CylinderPatchCurve>,
    ) -> Option<()> {
        if self.remaining == 0 || out.len() >= 128 {
            return None;
        }
        let [a, b] = domain;
        if let Some((q, arc)) = project(p, domain) {
            let patch = self.sides[q];
            let result = verify_parameter_correspondence(
                c,
                &arc,
                &self.model.faces[patch].surface,
                &[[a, a], [b, b]],
                false,
                self.tolerance,
                self.remaining.min(16),
            )
            .ok()?;
            self.remaining = self.remaining.saturating_sub(result.cells.max(1));
            if result.status == Status::WithinTolerance {
                out.push(CylinderPatchCurve {
                    patch,
                    arcs: vec![arc],
                });
                return Some(());
            }
            if result.status == Status::Mismatch {
                return None;
            }
        } else {
            self.remaining -= 1;
        }
        let mid = a + (b - a) * 0.5;
        if depth == 0 || mid <= a || mid >= b {
            return None;
        }
        let t = (mid - a) / (b - a);
        self.piece(c, restrict(&p, 0., t), [a, mid], depth - 1, out)?;
        self.piece(c, restrict(&p, t, 1.), [mid, b], depth - 1, out)
    }
}

#[cfg(test)]
pub(super) fn verify_lifts(model: &Model, c: &Curve, lifts: Option<&[CylinderPatchCurve]>) {
    let lifts = lifts.expect("side pcurves required on this case");
    assert!(!lifts.is_empty());
    let [mut t, end] = c.domain();
    for piece in lifts {
        for arc in &piece.arcs {
            let [lo, hi] = arc.domain();
            assert_eq!(
                lo, t,
                "the world clock must have neither gaps nor duplicates"
            );
            assert!(hi > lo);
            assert_eq!(arc.degree, 4);
            let s = &model.faces[piece.patch].surface;
            for i in 0..=32 {
                let x = if i == 32 {
                    hi
                } else {
                    lo + (hi - lo) * (i as f64 / 32.)
                };
                let uv = arc.evaluate(x).unwrap().point;
                let p = point3(
                    &s.evaluate(uv[0].clamp(0., 1.), uv[1].clamp(0., 1.))
                        .unwrap()
                        .point,
                );
                let w = point3(&c.evaluate(x).unwrap().point);
                assert!(norm(sub(p, w)) < 1e-9, "{x}: {p:?} vs {w:?}");
            }
            t = hi;
        }
    }
    assert_eq!(t, end);
}

#[test]
fn oblique_lift_visits_are_shared_and_no_partial_clock_escapes() {
    let plane = plane_sphere::plane_patch([-5., -6., 1.], [10., 0., 0.], [0., 12., 6.]);
    let cylinder = crate::analytic::cylinder(2., 8.).unwrap();
    let section = |max_boxes| {
        intersect_plane_cylinder(
            &plane,
            &cylinder,
            Options {
                max_boxes,
                ..Options::default()
            },
        )
        .unwrap()
    };
    let full = section(8192);
    let [
        PlaneCylinderComponent::Ellipse {
            curve, cylinder_uv, ..
        },
    ] = &full.components[..]
    else {
        panic!("{full:?}")
    };
    verify_lifts(&cylinder, curve, cylinder_uv.as_deref());
    assert!(full.boxes_visited >= 5);
    for limit in [1, 2, full.boxes_visited - 1] {
        let limited = section(limit);
        let [
            PlaneCylinderComponent::Ellipse {
                curve: world,
                cylinder_uv: None,
                plane_uv,
                ..
            },
        ] = &limited.components[..]
        else {
            panic!("partial lift escaped at {limit}")
        };
        assert_eq!(world, curve);
        assert!(!plane_uv.is_empty());
        assert_eq!(limited.boxes_visited, limit);
    }
}
