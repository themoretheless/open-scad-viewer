//! Recognition of analytic primitives (plane, sphere, cylinder, cone, torus)
//! from the coefficients of a rational B-spline surface.
//!
//! Samples are used ONLY to propose parameters (via [`super::primitive_fit`]).
//! Acceptance is decided from the original coefficients: the surface is split
//! into rational Bezier patches, the primitive's implicit equation is
//! substituted into the homogeneous patch polynomials in Bernstein form, and
//! the largest Bernstein coefficient bounds the implicit residual everywhere
//! on the patch (convex hull property). Each primitive's residual is then
//! converted into a distance bound with a factorization lower bound:
//!
//! * plane `n.x + o`: distance `= |F| / W`;
//! * sphere/cylinder `rho^2 - r^2 = (rho - r)(rho + r)`: distance `<= |G| / (W^2 r)`;
//! * cone (single nappe, patch strictly off the apex, `h >= h_min > 0`):
//!   `cos^2 a rho^2 - sin^2 a h^2 = (rho cos a - h sin a)(rho cos a + h sin a)`,
//!   distance `<= |G| / (W^2 h_min sin a)`;
//! * ring torus `T = (s - r^2)(s' - r^2)`, `s' - r^2 >= R^2 - r^2`:
//!   distance `<= |T| / (W^4 r (R^2 - r^2))`, with `T` taken from the distances to the
//!   centre circle where that rounds less.
//!
//! Floating-point rounding of the Bernstein products is covered by a
//! relative slack on the tracked coefficient magnitudes; the decomposition
//! into Bezier patches itself is a binary64 knot insertion and is not
//! separately interval-certified. Linear generators touching a cone apex
//! use an endpoint enclosure. Other missing factor bounds are refused.
use crate::analysis::primitive_fit::{fit_cone, fit_cylinder, fit_plane, fit_sphere, fit_torus};
use crate::{
    Result, check,
    surface::{Surface, SurfaceRefSampler},
};
mod cone;
mod sections;

/// Recognized analytic primitive with its parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AnalyticPrimitive {
    /// `normal . x + offset = 0`, unit normal.
    Plane {
        normal: [f64; 3],
        offset: f64,
    },
    Sphere {
        center: [f64; 3],
        radius: f64,
    },
    Cylinder {
        point: [f64; 3],
        axis: [f64; 3],
        radius: f64,
    },
    /// Single nappe opening along `axis` from `apex`, half angle in radians.
    Cone {
        apex: [f64; 3],
        axis: [f64; 3],
        half_angle: f64,
    },
    Torus {
        center: [f64; 3],
        axis: [f64; 3],
        major_radius: f64,
        minor_radius: f64,
    },
}

/// Accepted recognition: the primitive plus the coefficient-derived bound on
/// the distance of every surface point to it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Recognition {
    pub primitive: AnalyticPrimitive,
    pub distance_upper: f64,
}

/// Relative rounding slack applied to the tracked coefficient magnitudes. The longest chain
/// of products and sums below rounds a coefficient about a hundred times, by 1.2e-16 each.
const SLACK: f64 = 5e-14;
const GRID: usize = 13;

/// Tensor Bernstein polynomial with tracked magnitude (sum of |terms|).
#[derive(Clone)]
struct Poly {
    p: usize,
    q: usize,
    c: Vec<f64>,
    m: Vec<f64>,
}

fn binom(n: usize, k: usize) -> f64 {
    (0..k).fold(1., |acc, i| acc * (n - i) as f64 / (i + 1) as f64)
}

impl Poly {
    fn at(&self, i: usize, j: usize) -> usize {
        i * (self.q + 1) + j
    }
    fn mul(&self, o: &Poly) -> Poly {
        let (p, q) = (self.p + o.p, self.q + o.q);
        let mut c = vec![0.; (p + 1) * (q + 1)];
        let mut m = vec![0.; (p + 1) * (q + 1)];
        for i1 in 0..=self.p {
            for j1 in 0..=self.q {
                let a = self.c[self.at(i1, j1)];
                let am = self.m[self.at(i1, j1)];
                let fa = binom(self.p, i1) * binom(self.q, j1);
                for i2 in 0..=o.p {
                    for j2 in 0..=o.q {
                        let f = fa * binom(o.p, i2) * binom(o.q, j2)
                            / (binom(p, i1 + i2) * binom(q, j1 + j2));
                        let k = (i1 + i2) * (q + 1) + j1 + j2;
                        c[k] += f * a * o.c[o.at(i2, j2)];
                        m[k] += f * am * o.m[o.at(i2, j2)];
                    }
                }
            }
        }
        Poly { p, q, c, m }
    }
    /// [`Self::mul`] whose rounding is measured by the factors themselves instead of
    /// the terms they are sums of: less where a factor comes from a cancellation.
    fn product(&self, o: &Poly) -> Poly {
        let size = |p: &Poly, m: &[f64]| Poly {
            p: p.p,
            q: p.q,
            c: m.to_vec(),
            m: m.to_vec(),
        };
        let abs = |p: &Poly| size(p, &p.c.iter().map(|x| x.abs()).collect::<Vec<_>>());
        let (a, b, am, bm) = (abs(self), abs(o), size(self, &self.m), size(o, &o.m));
        let mut out = self.mul(o);
        out.m = a
            .mul(&bm)
            .lin(1., &am.mul(&b), 1.)
            .lin(1., &a.mul(&b), 1.)
            .lin(1., &am.mul(&bm), SLACK)
            .c;
        out
    }
    fn lin(&self, a: f64, o: &Poly, b: f64) -> Poly {
        debug_assert!(self.p == o.p && self.q == o.q);
        Poly {
            p: self.p,
            q: self.q,
            c: self
                .c
                .iter()
                .zip(&o.c)
                .map(|(x, y)| a * x + b * y)
                .collect(),
            m: self
                .m
                .iter()
                .zip(&o.m)
                .map(|(x, y)| a.abs() * x + b.abs() * y)
                .collect(),
        }
    }
    fn scale(&self, a: f64) -> Poly {
        Poly {
            p: self.p,
            q: self.q,
            c: self.c.iter().map(|x| a * x).collect(),
            m: self.m.iter().map(|x| a.abs() * x).collect(),
        }
    }
    /// Upper bound of |poly| over the patch.
    fn finite(&self) -> bool {
        self.c.iter().chain(&self.m).all(|x| x.is_finite())
    }
    fn abs_max(&self) -> f64 {
        if !self.finite() {
            return f64::INFINITY;
        }
        self.c
            .iter()
            .zip(&self.m)
            .map(|(c, m)| c.abs() + SLACK * m)
            .fold(0., f64::max)
    }
    fn min_lower(&self) -> f64 {
        if !self.finite() {
            return f64::NEG_INFINITY;
        }
        self.c
            .iter()
            .zip(&self.m)
            .map(|(c, m)| c - SLACK * m)
            .fold(f64::INFINITY, f64::min)
    }
    fn max_upper(&self) -> f64 {
        if !self.finite() {
            return f64::INFINITY;
        }
        self.c
            .iter()
            .zip(&self.m)
            .map(|(c, m)| c + SLACK * m)
            .fold(f64::NEG_INFINITY, f64::max)
    }
}

/// Homogeneous patch polynomials [wx, wy, wz, w].
fn homogeneous(patch: &Surface, origin: [f64; 3]) -> [Poly; 4] {
    let scale = patch.weights.iter().flatten().copied().fold(0., f64::max);
    let (p, q) = (patch.degree_u, patch.degree_v);
    std::array::from_fn(|k| {
        let mut c = Vec::with_capacity((p + 1) * (q + 1));
        for i in 0..=p {
            for j in 0..=q {
                let w = patch.weights[i][j] / scale;
                // The difference rounds by its own size, however far the patch lies.
                c.push(if k == 3 {
                    w
                } else {
                    w * (patch.control_points[i][j][k] - origin[k])
                });
            }
        }
        let m = c.iter().map(|x: &f64| x.abs()).collect();
        Poly { p, q, c, m }
    })
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let n = dot3(a, a).sqrt();
    (n.is_finite() && n > 0.).then(|| a.map(|x| x / n))
}

fn along(d: &[Poly; 3], e: [f64; 3]) -> Poly {
    d[0].scale(e[0]).lin(1., &d[1], e[1]).lin(1., &d[2], e[2])
}

fn square_norm(d: &[Poly; 3]) -> Poly {
    d[0].mul(&d[0])
        .lin(1., &d[1].mul(&d[1]), 1.)
        .lin(1., &d[2].mul(&d[2]), 1.)
}

/// Coefficient-certified distance bound of one patch to `primitive`, or `None`
/// when the factorization lower bound is unavailable on this patch.
fn patch_bound(patch: &Surface, primitive: &AnalyticPrimitive) -> Option<f64> {
    // Subtract the placement before multiplication. This keeps the
    // coefficient magnitudes local even on a translated part.
    let origin = match *primitive {
        AnalyticPrimitive::Plane { .. } => [0.; 3],
        AnalyticPrimitive::Sphere { center, .. } | AnalyticPrimitive::Torus { center, .. } => {
            center
        }
        AnalyticPrimitive::Cylinder { point, .. } => point,
        AnalyticPrimitive::Cone { apex, .. } => apex,
    };
    let [x, y, z, w] = homogeneous(patch, origin);
    let d = [x, y, z];
    let w = &w;
    let w_min = w.min_lower();
    if !(w_min > 0.) {
        return None;
    }
    let w2 = w.mul(w);
    let bound = match *primitive {
        AnalyticPrimitive::Plane { normal, offset: o } => {
            let f = d[0]
                .scale(normal[0])
                .lin(1., &d[1], normal[1])
                .lin(1., &d[2], normal[2])
                .lin(1., w, o);
            f.abs_max() / w_min
        }
        AnalyticPrimitive::Sphere { radius, .. } => {
            let g = square_norm(&d).lin(1., &w2, -radius * radius);
            g.abs_max() / (w_min * w_min * radius)
        }
        AnalyticPrimitive::Cylinder { axis, radius, .. } => {
            let a = along(&d, axis);
            let g = square_norm(&d)
                .lin(1., &a.mul(&a), -1.)
                .lin(1., &w2, -radius * radius);
            g.abs_max() / (w_min * w_min * radius)
        }
        AnalyticPrimitive::Cone {
            axis, half_angle, ..
        } => cone::bound(&d, w, axis, half_angle)?,
        AnalyticPrimitive::Torus {
            axis,
            major_radius: big,
            minor_radius: r,
            ..
        } => {
            let s = square_norm(&d);
            let a = along(&d, axis);
            let rho2 = s.lin(1., &a.mul(&a), -1.);
            let aa = s.lin(1., &w2, big * big - r * r);
            let t = aa.mul(&aa).lin(1., &rho2.mul(&w2), -4. * big * big);
            // The terms above are of the size R^4 however thin the ring is. The same
            // polynomial from the distances to the centre circle, with h = z^2 - r^2 and
            // e = rho^2 - R^2, is 4 R^2 h + (e + h)^2 and cancels nothing that large.
            let aa = a.product(&a);
            let h = aa.lin(1., &w2, -r * r);
            let e = d[0]
                .product(&d[0])
                .lin(1., &d[1].product(&d[1]), 1.)
                .lin(1., &d[2].product(&d[2]), 1.)
                .lin(1., &aa, -1.)
                .lin(1., &w2, -big * big);
            let g = e.lin(1., &h, 1.);
            let near = h.product(&w2).lin(4. * big * big, &g.product(&g), 1.);
            t.abs_max().min(near.abs_max()) / (w_min.powi(4) * r * (big * big - r * r))
        }
    };
    bound.is_finite().then_some(bound)
}

fn admissible(primitive: &AnalyticPrimitive) -> bool {
    match *primitive {
        AnalyticPrimitive::Plane { normal, offset } => {
            offset.is_finite() && (dot3(normal, normal) - 1.).abs() < 1e-12
        }
        AnalyticPrimitive::Sphere { center, radius } => {
            center.iter().all(|x| x.is_finite()) && radius.is_finite() && radius > 0.
        }
        AnalyticPrimitive::Cylinder {
            point,
            axis,
            radius,
        } => {
            point.iter().all(|x| x.is_finite())
                && (dot3(axis, axis) - 1.).abs() < 1e-12
                && radius.is_finite()
                && radius > 0.
        }
        AnalyticPrimitive::Cone {
            apex,
            axis,
            half_angle,
        } => {
            apex.iter().all(|x| x.is_finite())
                && (dot3(axis, axis) - 1.).abs() < 1e-12
                && half_angle > 0.
                && half_angle < std::f64::consts::FRAC_PI_2
        }
        AnalyticPrimitive::Torus {
            center,
            axis,
            major_radius,
            minor_radius,
        } => {
            center.iter().all(|x| x.is_finite())
                && (dot3(axis, axis) - 1.).abs() < 1e-12
                && minor_radius > 0.
                && major_radius > minor_radius
                && major_radius.is_finite()
        }
    }
}

/// Certify `surface` against a given primitive from its coefficients.
/// Returns the distance upper bound, or `None` when no bound is available.
pub fn certify_primitive(surface: &Surface, primitive: &AnalyticPrimitive) -> Result<Option<f64>> {
    surface.validate()?;
    check(
        admissible(primitive),
        "Primitive parameters must be finite with unit axes and admissible radii",
    )?;
    let patches = crate::core::surface_decompose::decompose(surface)?;
    Ok(bound_on(&patches, primitive))
}

fn bound_on(patches: &[Surface], primitive: &AnalyticPrimitive) -> Option<f64> {
    let mut worst = 0_f64;
    for patch in patches {
        match patch_bound(patch, primitive) {
            Some(b) => worst = worst.max(b),
            None => return None,
        }
    }
    Some(worst)
}

fn samples(surface: &Surface) -> Result<Vec<[f64; 3]>> {
    let sampler = SurfaceRefSampler::new(surface)?;
    let (p, q) = (surface.degree_u, surface.degree_v);
    let (n, m) = (
        surface.control_points.len(),
        surface.control_points[0].len(),
    );
    let du = [surface.knots_u[p], surface.knots_u[n]];
    let dv = [surface.knots_v[q], surface.knots_v[m]];
    let mut out = Vec::with_capacity(GRID * GRID);
    for i in 0..GRID {
        for j in 0..GRID {
            let s = (i as f64 + 0.5) / GRID as f64;
            let t = (j as f64 + 0.5) / GRID as f64;
            out.push(sampler.point(du[0] + s * (du[1] - du[0]), dv[0] + t * (dv[1] - dv[0]))?);
        }
    }
    Ok(out)
}

/// A torus whose tube is at least as wide as its ring, seen where it is outside of the axis,
/// as rounds of narrow corners are. No primitive of the certified kind: the places of a grid
/// lie on it within the tolerance, nothing is said about others.
pub fn seen_spindle_torus(surface: &Surface, tolerance: f64) -> Result<Option<AnalyticPrimitive>> {
    let points = samples(surface)?;
    let on = |primitive: &AnalyticPrimitive| {
        let AnalyticPrimitive::Torus { center, axis, major_radius, minor_radius } = *primitive
        else {
            return false;
        };
        let known = [major_radius, minor_radius].iter().all(|r| r.is_finite() && *r > 0.);
        known
            && major_radius <= minor_radius * (1. + 1e-6)
            && points.iter().all(|p| {
                let v: [f64; 3] = std::array::from_fn(|k| p[k] - center[k]);
                let height = dot3(v, axis);
                let out = (dot3(v, v) - height * height).max(0.).sqrt();
                ((out - major_radius).hypot(height) - minor_radius).abs() <= tolerance
            })
    };
    Ok(sections::proposals(&points).into_iter().find(on))
}

/// Recognize an analytic primitive within the absolute model tolerance.
/// A small sample only proposes parameters. All admitted candidates pass
/// the same bound on every nonempty knot cell. The costlier iterative fits
/// are reserved for surfaces whose parameter lines are not circular.
pub fn recognize_analytic_surface(
    surface: &Surface,
    tolerance: f64,
) -> Result<Option<Recognition>> {
    check(
        tolerance.is_finite() && tolerance > 0.,
        "Recognition tolerance must be positive and finite",
    )?;
    let points = samples(surface)?;
    let patches = crate::core::surface_decompose::decompose(surface)?;
    let accept = |primitive: AnalyticPrimitive| -> Option<Recognition> {
        if !admissible(&primitive) {
            return None;
        }
        let distance_upper = bound_on(&patches, &primitive)?;
        (distance_upper <= tolerance).then_some(Recognition {
            primitive,
            distance_upper,
        })
    };
    // A closed periodic ruled surface (degree 1 in V) cannot be a sphere or
    // torus: both have nonzero Gaussian curvature. Skip the iterative sphere
    // and torus fits, which otherwise run full Levenberg-Marquardt solves on
    // every cylinder/cone chart.
    let closed_ruled = surface.degree_v == 1 && (surface.periodic_u || surface.closed_u());
    if let Ok(f) = fit_plane(&points)
        && let Some(normal) = unit(f.normal)
        && let Some(r) = accept(AnalyticPrimitive::Plane {
            normal,
            offset: f.offset,
        })
    {
        return Ok(Some(r));
    }
    if !closed_ruled
        && let Ok(f) = fit_sphere(&points)
        && let Some(r) = accept(AnalyticPrimitive::Sphere {
            center: f.center,
            radius: f.radius,
        })
    {
        return Ok(Some(r));
    }
    if let Some(r) = sections::proposals(&points).into_iter().find_map(accept) {
        return Ok(Some(r));
    }
    if let Ok(f) = fit_cylinder(&points)
        && let Some(axis) = unit(f.direction)
        && let Some(r) = accept(AnalyticPrimitive::Cylinder {
            point: f.point_on_axis,
            axis,
            radius: f.radius,
        })
    {
        return Ok(Some(r));
    }
    if let Ok(f) = fit_cone(&points)
        && let Some(axis) = unit(f.axis)
        && let Some(r) = accept(AnalyticPrimitive::Cone {
            apex: f.vertex,
            axis,
            half_angle: f.half_angle,
        })
    {
        return Ok(Some(r));
    }
    if !closed_ruled
        && let Ok(f) = fit_torus(&points)
        && let Some(axis) = unit(f.axis)
    {
        return Ok(accept(AnalyticPrimitive::Torus {
            center: f.center,
            axis,
            major_radius: f.major_radius,
            minor_radius: f.minor_radius,
        }));
    }
    Ok(None)
}
