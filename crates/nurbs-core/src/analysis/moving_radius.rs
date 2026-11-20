//! Correlated Bernstein bounds for |S(u,v)-C(u)|^2-r(u)^2.
//! All original knot cells participate; no fitted surface or sample admission.
use crate::{Result, check, curve::Curve, interval_eval::Interval as I, surface::Surface};
type Poly = Vec<Vec<I>>;
pub mod curves;
/// Conservative radius relation for caller-owned native expression enclosures.
/// This is a local bound, never a Surface or whole-domain certificate.
pub struct ExpressionBound {
    pub squared_residual: [f64; 2],
    pub error_lower: f64,
    pub error_upper: f64,
}
pub(crate) fn refine_expression_bound(
    mut direct: ExpressionBound,
    residual: [f64; 2],
    radius: [f64; 2],
) -> Result<ExpressionBound> {
    let residual = I::new(
        direct.squared_residual[0].max(residual[0]),
        direct.squared_residual[1].min(residual[1]),
    )?;
    let maximum = residual.lo.abs().max(residual.hi.abs());
    let mut upper = maximum.sqrt().next_up();
    if radius[0] > 0. {
        upper = upper.min(I::point(maximum).div(I::point(radius[0]))?.hi);
    }
    let minimum = if residual.lo > 0. {
        residual.lo
    } else if residual.hi < 0. {
        -residual.hi
    } else {
        0.
    };
    // |S-C| <= r_upper + direct error, hence this bounds |S-C|+r.
    let denominator = I::point(2.)
        .mul(I::point(radius[1]))?
        .add(I::point(direct.error_upper))?
        .hi;
    if minimum > 0. && denominator > 0. {
        direct.error_lower = direct
            .error_lower
            .max(I::point(minimum).div(I::point(denominator))?.lo.max(0.));
    }
    direct.error_upper = direct.error_upper.min(upper);
    direct.squared_residual = [residual.lo, residual.hi];
    Ok(direct)
}
pub fn bound_expression(
    position: [[f64; 2]; 3],
    centers: [[f64; 2]; 3],
    radius: [f64; 2],
) -> Result<ExpressionBound> {
    check(
        position
            .iter()
            .chain(centers.iter())
            .chain(std::iter::once(&radius))
            .all(|r| r.iter().all(|x| x.is_finite()) && r[0] <= r[1])
            && radius[0] >= 0.,
        "Finite expression and center enclosures with nonnegative radius",
    )?;
    let mut distance_squared = I::point(0.);
    for axis in 0..3 {
        let delta = I::new(position[axis][0], position[axis][1])?
            .sub(I::new(centers[axis][0], centers[axis][1])?)?;
        let square = delta.mul(delta)?;
        distance_squared = distance_squared.add(I::new(square.lo.max(0.), square.hi)?)?;
    }
    let r = I::new(radius[0], radius[1])?;
    let residual = distance_squared.sub(r.mul(r)?)?;
    let maximum = residual.lo.abs().max(residual.hi.abs());
    let mut error = maximum.sqrt().next_up();
    if radius[0] > 0. {
        error = error.min(I::point(maximum).div(I::point(radius[0]))?.hi);
    }
    let minimum = if residual.lo > 0. {
        residual.lo
    } else if residual.hi < 0. {
        -residual.hi
    } else {
        0.
    };
    let denominator = I::point(distance_squared.hi.sqrt().next_up())
        .add(I::point(radius[1]))?
        .hi;
    let lower = if minimum > 0. && denominator > 0. {
        I::point(minimum).div(I::point(denominator))?.lo.max(0.)
    } else {
        0.
    };
    Ok(ExpressionBound {
        squared_residual: [residual.lo, residual.hi],
        error_lower: lower,
        error_upper: error,
    })
}
pub struct Certificate {
    surface: Surface,
    centers: Curve,
    radius: Curve,
    error_upper: f64,
    residual: [f64; 2],
}
impl Certificate {
    pub fn surface(&self) -> &Surface {
        &self.surface
    }
    pub fn centers(&self) -> &Curve {
        &self.centers
    }
    /// Radius is coordinate zero of the original two-dimensional law curve.
    pub fn radius(&self) -> &Curve {
        &self.radius
    }
    pub fn error_upper(&self) -> f64 {
        self.error_upper
    }
    pub fn squared_residual(&self) -> [f64; 2] {
        self.residual
    }
}
pub struct Report {
    pub certificate: Option<Certificate>,
    pub squared_residual: Option<[f64; 2]>,
    pub error_upper: Option<f64>,
    pub cells: usize,
    pub work: u64,
    pub uncertain_uv: Option<[[f64; 2]; 2]>,
    /// Parameter location and outward lower bound on absolute radius error.
    pub violation: Option<RadiusViolation>,
    pub reason: &'static str,
}

pub struct RadiusViolation {
    pub uv: [f64; 2],
    pub error_lower: f64,
}

fn point_violation(
    surface: &Surface, center: &Curve, radius: &Curve, uv: [f64; 2], tolerance: f64,
) -> Result<Option<RadiusViolation>> {
    use crate::interval_eval::{evaluate_interval, evaluate_surface_interval};
    let point = evaluate_surface_interval(surface, I::point(uv[0]), I::point(uv[1]))?;
    let center = evaluate_interval(center, I::point(uv[0]))?;
    let radii = evaluate_interval(radius, I::point(uv[0]))?;
    let as_box = |values: &[I]| std::array::from_fn(|i| [values[i].lo, values[i].hi]);
    // Positivity is already known from the valid input radius law.
    let bound = bound_expression(
        as_box(&point), as_box(&center), [radii[0].lo.max(0.), radii[0].hi.max(0.)],
    )?;
    Ok((bound.error_lower > tolerance).then_some(RadiusViolation {
        uv, error_lower: bound.error_lower,
    }))
}
// Product degree is at most 48. These binomial integers and their u64
// recurrence intermediates are exact; ratios are formed outward below.
fn choose(n: usize, k: usize) -> f64 {
    let mut x = 1u64;
    for i in 0..k.min(n - k) {
        x = x * (n - i) as u64 / (i + 1) as u64;
    }
    x as f64
}
pub(crate) fn mul(a: &Poly, b: &Poly, work: &mut u64, max: u64) -> Result<Option<Poly>> {
    let count = (a.len() * a[0].len() * b.len() * b[0].len()) as u64;
    if count > max - *work {
        return Ok(None);
    }
    *work += count;
    let degrees = [a.len() - 1, a[0].len() - 1, b.len() - 1, b[0].len() - 1];
    let mut out =
        vec![vec![I::point(0.); degrees[1] + degrees[3] + 1]; degrees[0] + degrees[2] + 1];
    for (i, row) in a.iter().enumerate() {
        for (j, &x) in row.iter().enumerate() {
            for (k, other) in b.iter().enumerate() {
                for (l, &y) in other.iter().enumerate() {
                    let f = I::point(choose(degrees[0], i))
                        .mul(I::point(choose(degrees[2], k)))?
                        .div(I::point(choose(degrees[0] + degrees[2], i + k)))?
                        .mul(I::point(choose(degrees[1], j)))?
                        .mul(I::point(choose(degrees[3], l)))?
                        .div(I::point(choose(degrees[1] + degrees[3], j + l)))?;
                    out[i + k][j + l] = out[i + k][j + l].add(x.mul(y)?.mul(f)?)?;
                }
            }
        }
    }
    Ok(Some(out))
}
pub(crate) fn sub(a: Poly, b: &Poly) -> Result<Poly> {
    a.into_iter()
        .zip(b)
        .map(|(row, other)| row.into_iter().zip(other).map(|(x, &y)| x.sub(y)).collect())
        .collect()
}
pub(crate) fn curve_net(
    c: &Curve,
    span: usize,
    domain: [f64; 2],
    origin: &[f64],
) -> Result<Vec<Vec<I>>> {
    let raw = crate::curve_distance::restricted_controls(c, span, I::new(domain[0], domain[1])?)?;
    let d = c.control_points[0].len();
    raw.into_iter()
        .map(|mut h| {
            for k in 0..d {
                h[k] = h[k].add(
                    I::point(c.control_points[span - c.degree][k])
                        .sub(I::point(origin[k]))?
                        .mul(h[d])?,
                )?;
            }
            Ok(h)
        })
        .collect()
}
fn span(knots: &[f64], degree: usize, n: usize, d: [f64; 2]) -> usize {
    (degree..n)
        .find(|&i| knots[i] < knots[i + 1] && knots[i] <= d[0] && d[1] <= knots[i + 1])
        .unwrap()
}
fn cell(
    s: &Surface,
    c: &Curve,
    r: &Curve,
    uv: [[f64; 2]; 2],
    work: &mut u64,
    max: u64,
    reason: &mut &'static str,
) -> Result<Option<([f64; 2], f64)>> {
    let indices = [
        span(&s.knots_u, s.degree_u, s.control_points.len(), uv[0]),
        span(&s.knots_v, s.degree_v, s.control_points[0].len(), uv[1]),
    ];
    let cs = span(&c.knots, c.degree, c.control_points.len(), uv[0]);
    let rs = span(&r.knots, r.degree, r.control_points.len(), uv[0]);
    let origin = &c.control_points[cs - c.degree];
    let mut net = crate::curve_surface_composition::surface_net_on(s, indices, uv)?;
    for row in &mut net {
        for h in row {
            for k in 0..3 {
                h[k] = h[k].sub(I::point(origin[k]).mul(h[3])?)?;
            }
        }
    }
    let centers = curve_net(c, cs, uv[0], origin)?;
    let radius = curve_net(r, rs, uv[0], &[0., 0.])?;
    let rlo = r
        .control_points
        .iter()
        .map(|p| p[0])
        .fold(f64::INFINITY, f64::min);
    bound_coefficient_nets(
        CoefficientNets {
            net: &net,
            centers: &centers,
            radius: &radius,
        },
        0,
        rlo,
        work,
        max,
        reason,
    )
}
/// Homogeneous point coefficients with the center and radius law nets of one
/// moving-radius expression.
#[derive(Clone, Copy)]
pub(crate) struct CoefficientNets<'a> {
    pub net: &'a [Vec<[I; 4]>],
    pub centers: &'a [Vec<I>],
    pub radius: &'a [Vec<I>],
}
/// Correlated homogeneous polynomial residual. Caller-owned interval nets
/// carry no geometry admission. Both law nets vary along the selected axis.
pub(crate) fn bound_coefficient_nets(
    nets: CoefficientNets<'_>,
    axis: usize,
    rlo: f64,
    work: &mut u64,
    max: u64,
    reason: &mut &'static str,
) -> Result<Option<([f64; 2], f64)>> {
    let CoefficientNets {
        net,
        centers,
        radius,
    } = nets;
    check(
        axis < 2
            && !net.is_empty()
            && !net[0].is_empty()
            && net.iter().all(|r| r.len() == net[0].len())
            && !centers.is_empty()
            && !radius.is_empty()
            && centers.iter().all(|h| h.len() == 4)
            && radius.iter().all(|h| h.len() == 3)
            && rlo.is_finite()
            && rlo >= 0.
            && *work <= max,
        "Match homogeneous radius coefficient nets and work",
    )?;
    let degrees = [net.len() - 1, net[0].len() - 1];
    if (0..2).any(|a| {
        2 * (degrees[a]
            + if a == axis {
                centers.len() + radius.len() - 2
            } else {
                0
            })
            > 48
    }) {
        *reason = "moving-radius-degree-unproven";
        return Ok(None);
    }
    let sp = |k| {
        net.iter()
            .map(|row| row.iter().map(|h| h[k]).collect())
            .collect::<Poly>()
    };
    let cp = |k| {
        if axis == 0 {
            centers.iter().map(|h| vec![h[k]]).collect::<Poly>()
        } else {
            vec![centers.iter().map(|h| h[k]).collect()]
        }
    };
    let rp = |k| {
        if axis == 0 {
            radius.iter().map(|h| vec![h[k]]).collect::<Poly>()
        } else {
            vec![radius.iter().map(|h| h[k]).collect()]
        }
    };
    macro_rules! product {
        ($a:expr,$b:expr) => {
            match mul(&$a, &$b, work, max)? {
                Some(p) => p,
                None => return Ok(None),
            }
        };
    }
    let sc = product!(sp(3), cp(3));
    let denominator = product!(sc, rp(2));
    let denominator = product!(denominator, denominator);
    let radial = product!(sc, rp(0));
    let radial = product!(radial, radial);
    let mut residual = radial
        .iter()
        .map(|row| row.iter().map(|x| I::new(-x.hi, -x.lo)).collect())
        .collect::<Result<Poly>>()?;
    for k in 0..3 {
        let delta = sub(product!(sp(k), cp(3)), &product!(cp(k), sp(3)))?;
        let delta = product!(delta, rp(2));
        let squared = product!(delta, delta);
        for (row, other) in residual.iter_mut().zip(squared) {
            for (a, b) in row.iter_mut().zip(other) {
                *a = a.add(b)?;
            }
        }
    }
    let mut bounds = [f64::INFINITY, f64::NEG_INFINITY];
    for (row, other) in residual.iter().zip(&denominator) {
        for (a, b) in row.iter().zip(other) {
            if b.lo <= 0. {
                *reason = "moving-radius-denominator-unresolved";
                return Ok(None);
            }
            let q = a.div(*b)?;
            bounds[0] = bounds[0].min(q.lo);
            bounds[1] = bounds[1].max(q.hi);
        }
    }
    let max_residual = bounds[0].abs().max(bounds[1].abs());
    let mut error = max_residual.sqrt().next_up();
    if rlo > 0. {
        // |d-r| = |d²-r²|/(d+r). The signed residual gives a lower
        // bound on d² even when the center and skin move together.
        let r = I::point(rlo);
        let d2 = r.mul(r)?.add(I::point(bounds[0]))?.lo;
        let d = d2.max(0.).sqrt().next_down().max(0.);
        let denominator = r.add(I::point(d))?.lo.max(rlo);
        error = error.min(I::point(max_residual).div(I::point(denominator))?.hi);
    }
    Ok(Some((bounds, error)))
}
/// Radius-law coordinate zero is nonnegative; all source U domains must agree.
/// Only complete coverage with a distance error <= tolerance admits a certificate.
/// This is a radius relation, not normal alignment, curvature, or regularity.
pub fn qualify(
    s: &Surface,
    c: &Curve,
    r: &Curve,
    tolerance: f64,
    max_cells: usize,
    max_work: u64,
) -> Result<Report> {
    s.validate()?;
    c.validate()?;
    r.validate()?;
    let du = [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]];
    check(
        s.control_points[0][0].len() == 3
            && c.control_points[0].len() == 3
            && r.control_points[0].len() == 2
            && !s.periodic_u
            && !s.periodic_v
            && !c.periodic
            && !r.periodic
            && du == c.domain()
            && du == r.domain()
            && r.control_points.iter().all(|p| p[0] >= 0.)
            && r.weights.iter().all(|w| *w > 0.)
            && tolerance.is_finite()
            && tolerance > 0.
            && (1..=100000).contains(&max_cells)
            && (1..=100_000_000).contains(&max_work),
        "Choose original charts and nonnegative radius law on the same U domain with bounded work",
    )?;
    let mut out = Report {
        certificate: None,
        squared_residual: None,
        error_upper: None,
        cells: 0,
        work: 0,
        uncertain_uv: None,
        violation: None,
        reason: "moving-radius-degree-unproven",
    };
    if [s.degree_u, s.degree_v, c.degree, r.degree]
        .into_iter()
        .any(|d| d > 8)
    {
        return Ok(out);
    }
    let mut cuts = s
        .knots_u
        .iter()
        .chain(&c.knots)
        .chain(&r.knots)
        .copied()
        .filter(|&t| du[0] <= t && t <= du[1])
        .collect::<Vec<_>>();
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let mut bounds = [f64::INFINITY, f64::NEG_INFINITY];
    let mut error = 0_f64;
    let mut worst_uv = None;
    let mut pending = Vec::new();
    for u in cuts.windows(2) {
        for v in s.degree_v..s.control_points[0].len() {
            if s.knots_v[v] >= s.knots_v[v + 1] {
                continue;
            }
            let uv = [[u[0], u[1]], [s.knots_v[v], s.knots_v[v + 1]]];
            out.uncertain_uv = Some(uv);
            out.reason = "moving-radius-work-limit";
            if out.cells == max_cells {
                return Ok(out);
            }
            out.cells += 1;
            let Some((b, e)) = cell(s, c, r, uv, &mut out.work, max_work, &mut out.reason)? else {
                return Ok(out);
            };
            pending.push((uv, b, e, 0_u8));
        }
    }
    if let Some(&(uv, _, e, _)) = pending.iter().max_by(|a, b| a.2.total_cmp(&b.2)).filter(|cell| cell.2 > tolerance) {
        // Test a few interior points of the widest original enclosure.
        // Point checks can reject only, and share the same work ledger.
        let point_work = 32 * (
            (s.control_points.len() as u64) * (s.control_points[0].len() as u64)
                + c.control_points.len() as u64 + r.control_points.len() as u64
        );
        let u = uv[0][0] * 0.5 + uv[0][1] * 0.5;
        let reserve = if e <= 4. * tolerance { 2 } else { 0 };
        for fraction in [0.5, 0.25, 0.75] {
            if point_work > max_work - out.work || out.cells + reserve >= max_cells {
                break;
            }
            out.work += point_work;
            out.cells += 1;
            let v = uv[1][0] * (1. - fraction) + uv[1][1] * fraction;
            if let Ok(Some(violation)) = point_violation(s, c, r, [u, v], tolerance) {
                out.violation = Some(violation);
                break;
            }
        }
    }
    while let Some((uv, b, e, depth)) = pending.pop() {
        // Preserve the already valid parent bound if either child
        // cannot be inspected under the remaining shared budget.
        if out.violation.is_none() && e > tolerance && e <= 4. * tolerance && depth < 4
            && out.cells.saturating_add(2) <= max_cells
        {
            let axis = if depth % 2 == 0 { 1 } else { 0 };
            let [low, high] = uv[axis];
            let mid = low * 0.5 + high * 0.5;
            if low < mid && mid < high {
                let (mut left, mut right) = (uv, uv);
                left[axis][1] = mid;
                right[axis][0] = mid;
                let mut reason = "moving-radius-work-limit";
                out.cells += 1;
                if let Some((lb, le)) = cell(s, c, r, left, &mut out.work, max_work, &mut reason)? {
                    out.cells += 1;
                    if let Some((rb, re)) = cell(s, c, r, right, &mut out.work, max_work, &mut reason)? {
                        let inherit = |child: [f64; 2]| [b[0].max(child[0]), b[1].min(child[1])];
                        pending.push((right, inherit(rb), re.min(e), depth + 1));
                        pending.push((left, inherit(lb), le.min(e), depth + 1));
                        continue;
                    }
                }
            }
        }
        bounds[0] = bounds[0].min(b[0]);
        bounds[1] = bounds[1].max(b[1]);
        if e > error {
            worst_uv = Some(uv);
        }
        error = error.max(e);
    }
    out.squared_residual = Some(bounds);
    out.error_upper = Some(error);
    if error <= tolerance {
        out.certificate = Some(Certificate {
            surface: s.clone(),
            centers: c.clone(),
            radius: r.clone(),
            error_upper: error,
            residual: bounds,
        });
        out.uncertain_uv = None;
        out.reason = "moving-radius-qualified";
    } else {
        out.reason = if out.violation.is_some() {
            "moving-radius-tolerance-violation"
        } else {
            "moving-radius-error-unqualified"
        };
        out.uncertain_uv = worst_uv;
    }
    Ok(out)
}
/// Correlated displacement hull on a positive rectangle of continuous original
/// charts. This is internal proof machinery for moving-envelope qualification.
pub(crate) fn radial_box(
    s: &Surface,
    c: &Curve,
    uv: [[f64; 2]; 2],
    max_work: u64,
    max_center_spans: usize,
) -> Result<(Option<[I; 3]>, u64, usize)> {
    let mut work = 0;
    let mut center_spans = 0;
    let mut cuts = vec![uv[0][0], uv[0][1]];
    cuts.extend(
        s.knots_u
            .iter()
            .chain(&c.knots)
            .copied()
            .filter(|&x| uv[0][0] < x && x < uv[0][1]),
    );
    cuts.sort_by(f64::total_cmp);
    cuts.dedup();
    let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
    for u in cuts.windows(2) {
        for v in s.degree_v..s.control_points[0].len() {
            let section = [
                [u[0], u[1]],
                [uv[1][0].max(s.knots_v[v]), uv[1][1].min(s.knots_v[v + 1])],
            ];
            if section[1][0] >= section[1][1] {
                continue;
            }
            if center_spans == max_center_spans {
                return Ok((None, work, center_spans));
            }
            center_spans += 1;
            let su = span(&s.knots_u, s.degree_u, s.control_points.len(), section[0]);
            let cu = span(&c.knots, c.degree, c.control_points.len(), section[0]);
            let origin = &c.control_points[cu - c.degree];
            let mut net = crate::curve_surface_composition::surface_net_on(s, [su, v], section)?;
            for row in &mut net {
                for h in row {
                    for k in 0..3 {
                        h[k] = h[k].sub(I::point(origin[k]).mul(h[3])?)?;
                    }
                }
            }
            let center = curve_net(c, cu, section[0], origin)?;
            let sp = |k| {
                net.iter()
                    .map(|row| row.iter().map(|h| h[k]).collect())
                    .collect::<Poly>()
            };
            let cp = |k| center.iter().map(|h| vec![h[k]]).collect::<Poly>();
            macro_rules! product {
                ($a:expr,$b:expr) => {
                    match mul(&$a, &$b, &mut work, max_work)? {
                        Some(p) => p,
                        None => return Ok((None, work, center_spans)),
                    }
                };
            }
            let denominator = product!(sp(3), cp(3));
            for k in 0..3 {
                let delta = sub(product!(sp(k), cp(3)), &product!(cp(k), sp(3)))?;
                for (row, other) in delta.iter().zip(&denominator) {
                    for (a, b) in row.iter().zip(other) {
                        if b.lo <= 0. {
                            return Ok((None, work, center_spans));
                        }
                        let q = a.div(*b)?;
                        bounds[k][0] = bounds[k][0].min(q.lo);
                        bounds[k][1] = bounds[k][1].max(q.hi);
                    }
                }
            }
        }
    }
    Ok((
        Some([
            I::new(bounds[0][0], bounds[0][1])?,
            I::new(bounds[1][0], bounds[1][1])?,
            I::new(bounds[2][0], bounds[2][1])?,
        ]),
        work,
        center_spans,
    ))
}

#[cfg(test)]
mod tests {
    #[test]
    fn expression_radius_encloses_independent_distances_and_zero_law() {
        let bound = super::bound_expression([[3., 3.], [4., 4.], [0., 0.]], [[0.; 2]; 3], [5., 5.])
            .unwrap();
        assert!(bound.squared_residual[0] <= 0. && bound.squared_residual[1] >= 0.);
        assert!(bound.error_upper < 1e-10);
        let box_bound =
            super::bound_expression([[-3., 3.], [4., 4.], [0., 0.]], [[0.; 2]; 3], [4., 5.])
                .unwrap();
        for x in [-3_f64, -1., 0., 1., 3.] {
            for radius in [4., 4.5, 5.] {
                let error = ((x * x + 16.).sqrt() - radius).abs();
                assert!(error <= box_bound.error_upper);
            }
        }
        let zero = super::bound_expression([[3., 3.], [4., 4.], [0., 0.]], [[0.; 2]; 3], [0., 0.])
            .unwrap();
        assert!(zero.error_upper >= 5.);
        assert!(zero.error_lower <= 5. && zero.error_lower > 4.9);
        let wrong = super::bound_expression([[3., 3.], [4., 4.], [0., 0.]], [[0.; 2]; 3], [6., 6.])
            .unwrap();
        assert!(wrong.error_lower <= 1. && wrong.error_lower > 0.9 && wrong.error_upper >= 1.);
        assert!(super::bound_expression([[0.; 2]; 3], [[0.; 2]; 3], [-1., 0.]).is_err());
    }
    use super::*;
    fn tube() -> (Surface, Curve, Curve) {
        let weight = 0.5_f64.sqrt();
        let s = Surface {
            degree_u: 1,
            degree_v: 2,
            knots_u: vec![2., 2., 3., 4., 4.],
            knots_v: vec![5., 5., 5., 9., 9., 9.],
            control_points: [0., 1., 2.]
                .into_iter()
                .map(|z| vec![vec![1., 0., z], vec![1., 1., z], vec![0., 1., z]])
                .collect(),
            weights: vec![vec![1., weight, 1.]; 3],
            periodic_u: false,
            periodic_v: false,
        };
        let c = Curve {
            degree: 1,
            knots: vec![2., 2., 2.5, 4., 4.],
            control_points: vec![vec![0., 0., 0.], vec![0., 0., 0.5], vec![0., 0., 2.]],
            weights: vec![1.; 3],
            periodic: false,
        };
        let r = Curve {
            degree: 1,
            knots: vec![2., 2., 3.5, 4., 4.],
            control_points: vec![vec![1., 0.]; 3],
            weights: vec![1.; 3],
            periodic: false,
        };
        (s, c, r)
    }
    #[test]
    fn all_original_knots_and_independent_law_partitions_are_covered() {
        let (s, c, r) = tube();
        let out = qualify(&s, &c, &r, 1e-9, 4, 100_000_000).unwrap();
        assert!(
            out.certificate.is_some(),
            "{} {:?}",
            out.reason,
            out.error_upper
        );
        assert_eq!(out.cells, 4);
        let cert = out.certificate.unwrap();
        assert_eq!(cert.surface(), &s);
        assert_eq!(cert.centers(), &c);
        assert_eq!(cert.radius(), &r);
        // Independent point checks are regressions; the certificate authority
        // is the complete correlated original Bernstein enclosure.
        for u in [2., 2.2, 2.5, 3., 3.7, 4.] {
            for v in [5., 6., 8., 9.] {
                let p = s.evaluate(u, v).unwrap().point;
                let center = c.evaluate(u).unwrap().point;
                let d = (0..3)
                    .map(|k| (p[k] - center[k]).powi(2))
                    .sum::<f64>()
                    .sqrt();
                assert!((d - 1.).abs() <= cert.error_upper());
            }
        }
        let stopped = qualify(&s, &c, &r, 1e-9, 3, 100_000_000).unwrap();
        assert!(stopped.certificate.is_none());
        assert!(stopped.squared_residual.is_none());
        assert!(stopped.uncertain_uv.is_some());
        let stopped = qualify(&s, &c, &r, 1e-9, 4, 1).unwrap();
        assert!(stopped.certificate.is_none());
        assert!(stopped.work <= 1);
        let mut displaced = c.clone();
        for p in &mut displaced.control_points {
            p[0] = 0.1;
        }
        let fail = qualify(&s, &displaced, &r, 1e-9, 4, 100_000_000).unwrap();
        assert!(fail.certificate.is_none());
        assert_eq!(fail.reason, "moving-radius-error-unqualified");
    }
    #[test]
    fn refinement_qualifies_complete_radius_when_parent_bound_is_loose() {
        let surface = Surface {
            degree_u: 1,
            degree_v: 2,
            knots_u: vec![0., 0., 1., 1.],
            knots_v: vec![0., 0., 0., 1., 1., 1.],
            control_points: [0., 1.]
                .map(|z| vec![vec![1., 0., z], vec![1.0002, 0., z], vec![1., 0., z]])
                .to_vec(),
            weights: vec![vec![1.; 3]; 2],
            periodic_u: false,
            periodic_v: false,
        };
        let center = Curve::from_polyline(vec![vec![0., 0., 0.], vec![0., 0., 1.]]).unwrap();
        let radius = Curve::from_polyline(vec![vec![1., 0.]; 2]).unwrap();
        let tolerance = 0.000115;
        let coarse = qualify(&surface, &center, &radius, tolerance, 1, 100_000).unwrap();
        assert!(coarse.certificate.is_none());
        let exhausted = qualify(&surface, &center, &radius, tolerance, 3, coarse.work).unwrap();
        assert!(exhausted.certificate.is_none());
        assert_eq!(exhausted.error_upper, coarse.error_upper);
        let refined = qualify(&surface, &center, &radius, tolerance, 3, 100_000).unwrap();
        let certificate = refined.certificate.unwrap();
        assert!(certificate.error_upper() >= 0.0001);
        assert!(certificate.error_upper() <= tolerance);
        assert_eq!(refined.cells, 3);
    }

    #[test]
    fn invalid_radius_and_mismatched_parameter_domains_cannot_be_certified() {
        let (s, c, mut r) = tube();
        r.control_points[1][0] = -1.;
        assert!(qualify(&s, &c, &r, 1e-6, 4, 10000).is_err());
        let (_, mut c, r) = tube();
        c.knots = vec![1., 1., 2., 4., 4.];
        assert!(qualify(&s, &c, &r, 1e-6, 4, 10000).is_err());
    }
}
