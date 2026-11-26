//! Outward flux bounds for F_axis = S_axis - origin, whose divergence is one.
use crate::{Result, check, interval_eval::Interval as I, surface::Surface};
mod graph_density;
pub use graph_density::GraphDensity;
/// A single global reference height on the two transverse spatial axes.
#[derive(Clone, Copy)]
pub struct FluxHeight {
    origin: f64,
    anchor: [f64; 2],
    slopes: [f64; 3],
}
impl FluxHeight {
    pub fn constant(origin: f64) -> Self {
        Self {
            origin,
            anchor: [0.; 2],
            slopes: [0.; 3],
        }
    }
    /// Choose a bilinear field from the four poles of an axis-aligned graph.
    /// Rounded slopes still define a divergence-one field when shared by every face.
    pub fn from_bilinear(s: &Surface, axis: usize) -> Option<Self> {
        if axis >= 3
            || s.degree_u != 1
            || s.degree_v != 1
            || s.validate().is_err()
            || s.control_points.len() != 2
            || s.control_points[0].len() != 2
            || s.control_points[0][0].len() != 3
        {
            return None;
        }
        let p = &s.control_points;
        let [x, y] = [(axis + 1) % 3, (axis + 2) % 3];
        let a = &p[0][0];
        let d = &p[1][1];
        let (b, c) = if p[1][0][y] == a[y] {
            (&p[1][0], &p[0][1])
        } else {
            (&p[0][1], &p[1][0])
        };
        if b[y] != a[y] || c[x] != a[x] || d[x] != b[x] || d[y] != c[y] {
            return None;
        }
        let (dx, dy) = (b[x] - a[x], c[y] - a[y]);
        let slopes = [
            (b[axis] - a[axis]) / dx,
            (c[axis] - a[axis]) / dy,
            ((d[axis] - b[axis]) - (c[axis] - a[axis])) / dx / dy,
        ];
        slopes.iter().all(|v| v.is_finite()).then_some(Self {
            origin: a[axis],
            anchor: [a[x], a[y]],
            slopes,
        })
    }
    fn shift(self, x: I, y: I) -> Result<I> {
        if self.slopes == [0.; 3] {
            return Ok(I::point(0.));
        }
        let x = x.sub(I::point(self.anchor[0]))?;
        let y = y.sub(I::point(self.anchor[1]))?;
        x.mul(I::point(self.slopes[0]))?
            .add(y.mul(I::point(self.slopes[1]))?)?
            .add(x.mul(y)?.mul(I::point(self.slopes[2]))?)
    }
}
pub struct Bound {
    pub density: [f64; 2],
    pub integral: [f64; 2],
}
pub struct Report {
    pub bound: Option<Bound>,
    pub spans: usize,
}
/// Conservative chart flux from outward position and first-derivative bounds.
/// Derivatives must use the same parameters as `domain`. This numerical bound
/// carries no chart, trim, orientation or solid-admission authority.
pub fn bound_expression(
    position: [[f64; 2]; 3],
    derivatives: [[[f64; 2]; 3]; 2],
    domain: [[f64; 2]; 2],
    axis: usize,
    origin: f64,
    reversed: bool,
) -> Result<Bound> {
    check(
        axis < 3 && origin.is_finite(),
        "Choose a finite expression flux axis and origin",
    )?;
    let mut area = I::point(1.);
    for range in domain {
        I::new(range[0], range[1])?;
        area = area.mul(I::point(range[1]).sub(I::point(range[0]))?)?;
    }
    let p = position.map(|r| I::new(r[0], r[1]));
    let d = derivatives.map(|row| row.map(|r| I::new(r[0], r[1])));
    // Validate every component, including coordinates absent from this axis.
    for value in &p {
        value.clone()?;
    }
    for row in &d {
        for value in row {
            value.clone()?;
        }
    }
    let k = (axis + 1) % 3;
    let l = (axis + 2) % 3;
    let normal = d[0][k]
        .clone()?
        .mul(d[1][l].clone()?)?
        .sub(d[0][l].clone()?.mul(d[1][k].clone()?)?)?;
    let mut density = p[axis].clone()?.sub(I::point(origin))?.mul(normal)?;
    if reversed {
        density = density.mul(I::point(-1.))?;
    }
    let integral = density.mul(area)?;
    Ok(Bound {
        density: [density.lo, density.hi],
        integral: [integral.lo, integral.hi],
    })
}

#[cfg(test)]
mod expression_tests {
    use super::*;
    #[test]
    fn expression_flux_preserves_parameter_area_and_orientation() {
        let p = [[0., 2.], [0., 3.], [5., 5.]];
        let d = [
            [[1., 1.], [0., 0.], [0., 0.]],
            [[0., 0.], [1., 1.], [0., 0.]],
        ];
        let domain = [[0., 2.], [0., 3.]];
        for reversed in [false, true] {
            let b = bound_expression(p, d, domain, 2, 1., reversed).unwrap();
            let expected = if reversed { -24. } else { 24. };
            assert!(b.integral[0] <= expected && expected <= b.integral[1]);
            assert!(b.integral[1] - b.integral[0] < 1e-10);
        }
        assert!(bound_expression(p, d, [[2., 0.], [0., 3.]], 2, 1., false).is_err());
        assert!(bound_expression(p, d, domain, 3, 1., false).is_err());
        let mut invalid = p;
        invalid[0] = [f64::NAN; 2];
        assert!(bound_expression(invalid, d, domain, 2, 1., false).is_err());
    }
}
fn magnitude(x: I) -> f64 {
    x.lo.abs().max(x.hi.abs())
}
// Derivatives in normalized original knot coordinates. Product rule keeps
// the original rational chart; only the integration enclosure is tightened.
fn flux_derivative(
    j: &crate::surface_measure::jets::Jets,
    axis: usize,
    offset: I,
    derivative: [usize; 2],
) -> Result<I> {
    let mut result = I::point(0.);
    for a in 0..=derivative[0] {
        for b in 0..=derivative[1] {
            for c in 0..=derivative[0] - a {
                for d in 0..=derivative[1] - b {
                    let e = derivative[0] - a - c;
                    let f = derivative[1] - b - d;
                    let factorial = |n: usize| if n == 2 { 2. } else { 1. };
                    let coefficient = factorial(derivative[0]) * factorial(derivative[1])
                        / (factorial(a)
                            * factorial(c)
                            * factorial(e)
                            * factorial(b)
                            * factorial(d)
                            * factorial(f));
                    let mut position = j[a][b][axis];
                    if a + b == 0 {
                        position = position.add(offset)?;
                    }
                    let k = (axis + 1) % 3;
                    let l = (axis + 2) % 3;
                    let normal = j[c + 1][d][k]
                        .mul(j[e][f + 1][l])?
                        .sub(j[c + 1][d][l].mul(j[e][f + 1][k])?)?;
                    result = result.add(position.mul(normal)?.mul(I::point(coefficient))?)?;
                }
            }
        }
    }
    Ok(result)
}
// The midpoint remainder uses only pure first and second derivatives of height.
// Projected-coordinate derivatives and the projected Jacobian remain unchanged.
fn subtract_height_jets(
    j: &mut crate::surface_measure::jets::Jets,
    base: &[f64],
    axis: usize,
    height: FluxHeight,
) -> Result<()> {
    if height.slopes == [0.; 3] {
        return Ok(());
    }
    let x = (axis + 1) % 3;
    let y = (axis + 2) % 3;
    let px = j[0][0][x].add(I::point(base[x]).sub(I::point(height.anchor[0]))?)?;
    let py = j[0][0][y].add(I::point(base[y]).sub(I::point(height.anchor[1]))?)?;
    let [a, b, c] = height.slopes.map(I::point);
    j[0][0][axis] = j[0][0][axis].sub(a.mul(px)?.add(b.mul(py)?)?.add(c.mul(px)?.mul(py)?)?)?;
    let hx = a.add(c.mul(py)?)?;
    let hy = b.add(c.mul(px)?)?;
    for (u, v) in [(1, 0), (0, 1)] {
        let first = j[u][v];
        j[u][v][axis] = first[axis].sub(hx.mul(first[x])?.add(hy.mul(first[y])?)?)?;
        let second = j[2 * u][2 * v];
        let mixed = I::point(2.).mul(c)?.mul(first[x])?.mul(first[y])?;
        j[2 * u][2 * v][axis] =
            second[axis].sub(hx.mul(second[x])?.add(hy.mul(second[y])?)?.add(mixed)?)?;
    }
    Ok(())
}
fn taylor_integral(
    s: &Surface,
    span: [usize; 2],
    section: [[f64; 2]; 2],
    axis: usize,
    height: FluxHeight,
) -> Result<I> {
    let full = std::array::from_fn::<_, 2, _>(|a| {
        let knots = if a == 0 { &s.knots_u } else { &s.knots_v };
        I::point(knots[span[a] + 1]).sub(I::point(knots[span[a]]))
    });
    let full = [full[0].clone()?, full[1].clone()?];
    let mut widths = [I::point(0.); 2];
    let mut midpoint = [[0.; 2]; 2];
    for a in 0..2 {
        widths[a] = I::point(section[a][1])
            .sub(I::point(section[a][0]))?
            .div(full[a])?;
        let m = I::point(section[a][0])
            .add(I::point(section[a][1]))?
            .div(I::point(2.))?;
        midpoint[a] = [m.lo.max(section[a][0]), m.hi.min(section[a][1])];
    }
    let mut jets =
        crate::surface_measure::jets::calculate_partial_stable(s, span, section, [None; 2])?;
    let mut center =
        crate::surface_measure::jets::calculate_partial_stable(s, span, midpoint, [None; 2])?;
    let base = &s.control_points[span[0] - s.degree_u][span[1] - s.degree_v];
    subtract_height_jets(&mut jets, base, axis, height)?;
    subtract_height_jets(&mut center, base, axis, height)?;
    let offset = I::point(base[axis]).sub(I::point(height.origin))?;
    let f = flux_derivative(&center, axis, offset, [0, 0])?;
    let hessian = [[2, 0], [0, 2]].map(|d| flux_derivative(&jets, axis, offset, d));
    let error = I::point(magnitude(hessian[0].clone()?))
        .mul(widths[0])?
        .mul(widths[0])?
        .div(I::point(24.))?
        // Tensor midpoint integration is the composition of two 1D midpoint
        // rules. Their Peano bounds use only F_uu and F_vv over the rectangle;
        // no mixed derivative is needed in this iterated error bound.
        .add(
            I::point(magnitude(hessian[1].clone()?))
                .mul(widths[1])?
                .mul(widths[1])?
                .div(I::point(24.))?,
        )?;
    f.add(I::new(-error.hi, error.hi)?)?
        .mul(widths[0])?
        .mul(widths[1])
}
/// Derivatives are with respect to the original surface parameters. Physical
/// UV section area is applied exactly once, including non-unit knot domains.
/// If the section exceeds the span budget, no spans are integrated.
pub fn bound(
    s: &Surface,
    rectangle: [[f64; 2]; 2],
    axis: usize,
    origin: f64,
    max_spans: usize,
) -> Result<Report> {
    bound_with_height(s, rectangle, axis, FluxHeight::constant(origin), max_spans)
}

pub fn bound_with_height(
    s: &Surface,
    rectangle: [[f64; 2]; 2],
    axis: usize,
    height: FluxHeight,
    max_spans: usize,
) -> Result<Report> {
    let origin = height.origin;
    s.validate()?;
    check(
        axis < 3 && origin.is_finite() && max_spans <= 100000 && s.control_points[0][0].len() == 3,
        "Choose an original 3D chart and finite flux inputs",
    )?;
    for (axis, periodic) in [s.periodic_u, s.periodic_v].into_iter().enumerate() {
        if periodic {
            check(
                crate::periodic_trim::verify_surface_seam_identity(s, axis)?.is_some(),
                "Original periodic flux requires exact native seam identity",
            )?;
        }
    }
    let knots = [&s.knots_u, &s.knots_v];
    let degrees = [s.degree_u, s.degree_v];
    let counts = [s.control_points.len(), s.control_points[0].len()];
    check(
        (0..2).all(|a| {
            rectangle[a].iter().all(|x| x.is_finite())
                && rectangle[a][0] < rectangle[a][1]
                && rectangle[a][0] >= knots[a][degrees[a]]
                && rectangle[a][1] <= knots[a][counts[a]]
        }),
        "Flux rectangle must have positive area inside the original chart",
    )?;
    let mut out = Report {
        bound: None,
        spans: 0,
    };
    let mut total = I::point(0.);
    let mut density = [f64::INFINITY, f64::NEG_INFINITY];
    let intersecting_spans = |axis: usize| {
        crate::sweep_support::audit::nonempty_spans(knots[axis], degrees[axis], counts[axis])
            .into_iter()
            .filter(move |&i| {
                knots[axis][i] < rectangle[axis][1] && knots[axis][i + 1] > rectangle[axis][0]
            })
    };
    let u_spans: Vec<_> = intersecting_spans(0).collect();
    let v_spans: Vec<_> = intersecting_spans(1).collect();
    if u_spans.len().saturating_mul(v_spans.len()) > max_spans {
        return Ok(out);
    }
    for u in u_spans {
        for &v in &v_spans {
            let indices = [u, v];
            let section = std::array::from_fn(|a| {
                [
                    rectangle[a][0].max(knots[a][indices[a]]),
                    rectangle[a][1].min(knots[a][indices[a] + 1]),
                ]
            });
            out.spans += 1;
            let position = crate::surface_distance::rectangle_bounds(s, section)?;
            let j = crate::surface_injectivity::section_jacobian(s, indices, section)?;
            let b = (axis + 1) % 3;
            let c = (axis + 2) % 3;
            let normal = j[b][0].mul(j[c][1])?.sub(j[c][0].mul(j[b][1])?)?;
            let shift = height.shift(
                I::new(position[b][0], position[b][1])?,
                I::new(position[c][0], position[c][1])?,
            )?;
            let f = I::new(position[axis][0], position[axis][1])?
                .sub(I::point(origin))?
                .sub(shift)?
                .mul(normal)?;
            let area = I::point(section[0][1])
                .sub(I::point(section[0][0]))?
                .mul(I::point(section[1][1]).sub(I::point(section[1][0]))?)?;
            let coarse = f.mul(area)?;
            let refined = taylor_integral(s, indices, section, axis, height)?;
            total = total.add(coarse.intersect(refined.lo, refined.hi)?)?;
            density[0] = density[0].min(f.lo);
            density[1] = density[1].max(f.hi);
        }
    }
    if out.spans > 0 {
        out.bound = Some(Bound {
            density,
            integral: [total.lo, total.hi],
        });
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn plane() -> Surface {
        Surface {
            degree_u: 1,
            degree_v: 1,
            knots_u: vec![2., 2., 4., 4.],
            knots_v: vec![3., 3., 7., 7.],
            control_points: vec![
                vec![vec![0., 0., 5.], vec![0., 3., 5.]],
                vec![vec![2., 0., 5.], vec![2., 3., 5.]],
            ],
            weights: vec![vec![1.; 2]; 2],
            periodic_u: false,
            periodic_v: false,
        }
    }
    #[test]
    fn bilinear_reference_encloses_signed_flux_on_a_nonunit_chart() {
        let mut reference = plane();
        for point in reference.control_points.iter_mut().flatten() {
            point[2] = 3. + point[0] * point[1];
        }
        let height = FluxHeight::from_bilinear(&reference, 2).unwrap();
        let rect = [[2., 4.], [3., 7.]];
        for (s, expected) in [(reference.clone(), 0.), (plane(), 3.)] {
            let graph = GraphDensity::with_height(&s, 2, height)
                .unwrap()
                .bound(rect)
                .unwrap();
            assert!(graph.integral[0] <= expected && expected <= graph.integral[1]);
            assert!(graph.integral[1] - graph.integral[0] < 1e-10);
            let bound = bound_with_height(&s, rect, 2, height, 1)
                .unwrap()
                .bound
                .unwrap();
            assert!(bound.integral[0] <= expected && expected <= bound.integral[1]);
        }
        // Positive unequal weights reparameterize this plane without changing
        // its rectangular footprint or the independently known integral.
        let mut rational = plane();
        rational.weights[1][1] = 1.25;
        let mut sum = I::point(0.);
        for i in 0..8 {
            for j in 0..8 {
                let u = 2. + f64::from(i) * 0.25;
                let v = 3. + f64::from(j) * 0.5;
                let b = bound_with_height(&rational, [[u, u + 0.25], [v, v + 0.5]], 2, height, 1)
                    .unwrap()
                    .bound
                    .unwrap();
                sum = sum
                    .add(I::new(b.integral[0], b.integral[1]).unwrap())
                    .unwrap();
            }
        }
        assert!(sum.lo <= 3. && 3. <= sum.hi);
    }

    #[test]
    fn taylor_bounds_enclose_independent_polynomial_integrals_on_nonunit_domains() {
        let mut s = crate::polynomial::graph(
            [0., 1., 0., 1.],
            &[
                vec![0., 0., 0., 1.],
                vec![0.; 4],
                vec![0., 0., 1., 0.],
                vec![2., 0., 0., 0.],
            ],
        )
        .unwrap();
        s.knots_u.iter_mut().for_each(|x| *x = 2. + 3. * *x);
        s.knots_v.iter_mut().for_each(|x| *x = -4. + 2. * *x);
        let expected = 31. / 36.;
        let integrate = |n: usize| {
            let mut total = I::point(0.);
            for u in 0..n {
                for v in 0..n {
                    let section = [
                        [
                            2. + 3. * u as f64 / n as f64,
                            2. + 3. * (u + 1) as f64 / n as f64,
                        ],
                        [
                            -4. + 2. * v as f64 / n as f64,
                            -4. + 2. * (v + 1) as f64 / n as f64,
                        ],
                    ];
                    let value = bound(&s, section, 2, 0., 1).unwrap().bound.unwrap();
                    total = total
                        .add(I::new(value.integral[0], value.integral[1]).unwrap())
                        .unwrap();
                }
            }
            assert!(total.lo <= expected && expected <= total.hi, "{total:?}");
            total.hi - total.lo
        };
        let coarse = integrate(4);
        let fine = integrate(8);
        assert!(fine < coarse / 2.);
        let mut reversed = s.clone();
        reversed.control_points.reverse();
        let value = bound(&reversed, [[2., 5.], [-4., -2.]], 2, 0., 1)
            .unwrap()
            .bound
            .unwrap();
        assert!(value.integral[0] <= -expected && -expected <= value.integral[1]);
    }
    #[test]
    fn original_domain_area_and_flux_orientation_are_not_normalized_twice() {
        let s = plane();
        let r = bound(&s, [[2., 4.], [3., 7.]], 2, 0., 10)
            .unwrap()
            .bound
            .unwrap();
        assert!(r.integral[0] <= 30. && 30. <= r.integral[1]);
        assert!(r.integral[1] - r.integral[0] < 1e-10);
        let r = bound(&s, [[2., 3.], [3., 5.]], 2, 1., 10)
            .unwrap()
            .bound
            .unwrap();
        assert!(r.integral[0] <= 6. && 6. <= r.integral[1]);
        let mut reversed = s.clone();
        reversed.control_points.reverse();
        let r = bound(&reversed, [[2., 4.], [3., 7.]], 2, 0., 10)
            .unwrap()
            .bound
            .unwrap();
        assert!(r.integral[0] <= -30. && -30. <= r.integral[1]);
        assert!(
            bound(&s, [[2., 4.], [3., 7.]], 2, 0., 0)
                .unwrap()
                .bound
                .is_none()
        );
        assert!(bound(&s, [[2., 4.], [3., 7.]], 3, 0., 10).is_err());
    }
    #[test]
    fn span_partition_and_rational_density_enclose_original_point_samples() {
        let mut s = plane();
        s.knots_u = vec![2., 2., 3., 4., 4.];
        s.control_points
            .insert(1, vec![vec![1., 0., 5.], vec![1., 3., 5.]]);
        s.weights.insert(1, vec![1.; 2]);
        let r = bound(&s, [[2., 4.], [3., 7.]], 2, 0., 10).unwrap();
        assert_eq!(r.spans, 2);
        let r = r.bound.unwrap();
        assert!(r.integral[0] <= 30. && 30. <= r.integral[1]);
        let rejected = bound(&s, [[2., 4.], [3., 7.]], 2, 0., 1).unwrap();
        assert!(rejected.bound.is_none());
        assert_eq!(rejected.spans, 0);
        let affordable = bound(&s, [[3., 4.], [3., 7.]], 2, 0., 1).unwrap();
        assert_eq!(affordable.spans, 1);
        let integral = affordable.bound.unwrap().integral;
        assert!(integral[0] <= 15. && 15. <= integral[1]);
        let mut s = plane();
        s.weights = vec![vec![1., 2.], vec![3., 6.]];
        let r = bound(&s, [[2., 4.], [3., 7.]], 2, 0., 10)
            .unwrap()
            .bound
            .unwrap();
        for (u, v) in [(2.1, 3.1), (3., 5.), (3.9, 6.9)] {
            let p = s.evaluate(u, v).unwrap();
            // Independent finite differences only check sampled inclusion;
            // certificate authority is the outward original derivative bound.
            let h = 1e-5;
            let a = s.evaluate(u + h, v).unwrap().point;
            let b = s.evaluate(u - h, v).unwrap().point;
            let c = s.evaluate(u, v + h).unwrap().point;
            let d = s.evaluate(u, v - h).unwrap().point;
            let value = p.point[2]
                * ((a[0] - b[0]) * (c[1] - d[1]) - (a[1] - b[1]) * (c[0] - d[0]))
                / (4. * h * h);
            assert!(r.density[0] <= value && value <= r.density[1]);
        }
    }
}

#[cfg(test)]
#[path = "surface_flux/tensor_midpoint_tests.rs"]
mod tensor_midpoint_tests;
/// Exact polynomial integration is optional. Arithmetic/work refusal returns
/// no integral and reports the actual consumed allowance; no partial sum is a
/// full-patch enclosure. Varying original weights use rational interval flux.
pub struct PolynomialFluxReport {
    pub integral: Option<[f64; 2]>,
    pub work: usize,
    pub spans: usize,
}
pub fn polynomial_bound(
    s: &Surface,
    rectangle: [[f64; 2]; 2],
    axis: usize,
    origin: f64,
    max_spans: usize,
    limits: crate::ss_intersection::ExactSsAlgebraLimits,
) -> Result<PolynomialFluxReport> {
    crate::ss_intersection::original_polynomial_flux(s, rectangle, axis, origin, max_spans, limits)
}
