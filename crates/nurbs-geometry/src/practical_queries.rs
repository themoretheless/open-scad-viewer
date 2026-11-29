//! Practical differential-geometry and query helpers.
//!
//! These routines deliberately expose numerical samples, local candidates and
//! control-hull certificates as different kinds of evidence.  In particular,
//! ranked projections are local numerical candidates, sampled curvature ranges
//! are not global bounds, and only the two `*_distance_certificate` functions
//! return rigorous global distance enclosures (from the positive-weight convex
//! hull property and evaluated points).

use crate::bounds::Bounds;
use crate::curve::{find_span, Curve};
use crate::derivatives::basis_derivatives;
use crate::span_domains::{curve_span_domains, surface_domains};
use crate::surface::{Axis, Evaluation as SurfaceEvaluation, Surface};
use crate::{check, numeric, Result};

const MAX_BATCH: usize = 4096;

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    dot(&a, &b)
}
fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] - b[i])
}
fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + b[i])
}
fn mul3(a: [f64; 3], s: f64) -> [f64; 3] {
    a.map(|x| x * s)
}
fn norm3(a: [f64; 3]) -> f64 {
    dot3(a, a).sqrt()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn unit(a: [f64; 3], message: &'static str) -> Result<[f64; 3]> {
    let n = norm3(a);
    numeric(n.is_finite() && n > 0., message)?;
    Ok(mul3(a, 1. / n))
}
fn distance(a: &[f64], b: &[f64]) -> Result<f64> {
    let d2 = dot(
        &a.iter().zip(b).map(|(x, y)| x - y).collect::<Vec<_>>(),
        &a.iter().zip(b).map(|(x, y)| x - y).collect::<Vec<_>>(),
    );
    numeric(d2.is_finite(), "Distance exhausted finite precision")?;
    Ok(d2.sqrt())
}
fn curve3(c: &Curve, u: f64, order: usize) -> Result<Vec<Vec<f64>>> {
    check(
        c.control_points[0].len() == 3,
        "This differential query requires a 3D curve",
    )?;
    c.derivatives(u, order)
}

/// One checked batch item, including arbitrary-order derivatives.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveJet {
    pub parameter: f64,
    pub derivatives: Vec<Vec<f64>>,
}
/// One checked tensor batch item, including mixed partial derivatives.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceJet {
    pub parameters: [f64; 2],
    pub derivatives: Vec<Vec<[f64; 3]>>,
}

/// 1. Evaluate curve jets in one checked batch; all items use the same order.
pub fn curve_batch_jets(curve: &Curve, parameters: &[f64], order: usize) -> Result<Vec<CurveJet>> {
    curve.validate()?;
    check(
        parameters.len() <= MAX_BATCH,
        "Curve jet batch exceeds 4096 items",
    )?;
    parameters
        .iter()
        .map(|&parameter| {
            Ok(CurveJet {
                parameter,
                derivatives: curve.derivatives(parameter, order)?,
            })
        })
        .collect()
}

/// 2. Evaluate mixed surface jets in one checked batch with a common order.
pub fn surface_batch_jets(
    surface: &Surface,
    parameters: &[[f64; 2]],
    order: usize,
) -> Result<Vec<SurfaceJet>> {
    surface.validate()?;
    check(
        parameters.len() <= MAX_BATCH,
        "Surface jet batch exceeds 4096 items",
    )?;
    parameters
        .iter()
        .map(|&uv| {
            Ok(SurfaceJet {
                parameters: uv,
                derivatives: surface.derivatives(uv[0], uv[1], order)?,
            })
        })
        .collect()
}

/// Homogeneous curve jet: row k contains `(wP,w)` differentiated k times.
#[derive(Clone, Debug, PartialEq)]
pub struct HomogeneousCurveJet {
    pub derivatives: Vec<Vec<f64>>,
}
/// Homogeneous surface jet with the same triangular layout as `Surface::derivatives`.
#[derive(Clone, Debug, PartialEq)]
pub struct HomogeneousSurfaceJet {
    pub derivatives: Vec<Vec<[f64; 4]>>,
}

fn derivative_span(degree: usize, knots: &[f64], count: usize, u: f64) -> Result<usize> {
    let mut span = find_span(degree, knots, count, u)?;
    while span > degree && knots[span] == knots[span + 1] {
        span -= 1;
    }
    Ok(span)
}

/// 3. Differentiate a curve directly in projective space, before division.
pub fn curve_homogeneous_jet(curve: &Curve, u: f64, order: usize) -> Result<HomogeneousCurveJet> {
    curve.validate()?;
    let p = curve.degree;
    let span = derivative_span(p, &curve.knots, curve.control_points.len(), u)?;
    let basis = basis_derivatives(p, &curve.knots, span, u, order)?;
    let dim = curve.control_points[0].len() + 1;
    let mut out = vec![vec![0.; dim]; order + 1];
    for k in 0..=order {
        for j in 0..=p {
            let i = span - p + j;
            let w = curve.weights[i];
            for a in 0..dim - 1 {
                out[k][a] += basis[k][j] * w * curve.control_points[i][a];
            }
            out[k][dim - 1] += basis[k][j] * w;
        }
    }
    numeric(
        out.iter().flatten().all(|x| x.is_finite()),
        "Homogeneous curve jet exhausted finite precision",
    )?;
    Ok(HomogeneousCurveJet { derivatives: out })
}

/// 4. Differentiate a surface directly in projective space, before division.
pub fn surface_homogeneous_jet(
    surface: &Surface,
    uv: [f64; 2],
    order: usize,
) -> Result<HomogeneousSurfaceJet> {
    surface.validate()?;
    let (p, q) = (surface.degree_u, surface.degree_v);
    let su = derivative_span(p, &surface.knots_u, surface.control_points.len(), uv[0])?;
    let sv = derivative_span(q, &surface.knots_v, surface.control_points[0].len(), uv[1])?;
    let bu = basis_derivatives(p, &surface.knots_u, su, uv[0], order)?;
    let bv = basis_derivatives(q, &surface.knots_v, sv, uv[1], order)?;
    let mut out = vec![vec![[0.; 4]; order + 1]; order + 1];
    for k in 0..=order {
        for l in 0..=order - k {
            for i in 0..=p {
                for j in 0..=q {
                    let (iu, iv) = (su - p + i, sv - q + j);
                    let coefficient = bu[k][i] * bv[l][j] * surface.weights[iu][iv];
                    for a in 0..3 {
                        out[k][l][a] += coefficient * surface.control_points[iu][iv][a];
                    }
                    out[k][l][3] += coefficient;
                }
            }
        }
    }
    for (k, row) in out.iter_mut().enumerate() {
        row.truncate(order - k + 1);
    }
    numeric(
        out.iter().flatten().flatten().all(|x| x.is_finite()),
        "Homogeneous surface jet exhausted finite precision",
    )?;
    Ok(HomogeneousSurfaceJet { derivatives: out })
}

fn points_bounds<'a>(points: impl Iterator<Item = &'a Vec<f64>>) -> Result<Bounds> {
    let collected: Vec<Vec<f64>> = points.cloned().collect();
    crate::bounds::from_points(&collected)
}

/// 5. Certified bounds of one nonempty curve span from only its active poles.
pub fn curve_span_bounds(curve: &Curve, span: usize) -> Result<Bounds> {
    curve.validate()?;
    check(
        curve_span_domains(curve).iter().any(|(i, _)| *i == span),
        "Curve bounds require a nonempty knot span",
    )?;
    let first = span - curve.degree;
    points_bounds(curve.control_points[first..=span].iter())
}

/// 6. Conservative local bounds for a UV rectangle using only overlapping support.
pub fn surface_patch_bounds(surface: &Surface, rectangle: [[f64; 2]; 2]) -> Result<Bounds> {
    surface.validate()?;
    let domain = surface_domains(surface);
    check(
        (0..2).all(|a| {
            rectangle[a][0].is_finite()
                && rectangle[a][0] <= rectangle[a][1]
                && domain[a][0] <= rectangle[a][0]
                && rectangle[a][1] <= domain[a][1]
        }),
        "Surface patch bounds require an ordered rectangle inside the domain",
    )?;
    let overlap = |degree: usize, knots: &[f64], count: usize, range: [f64; 2], i: usize| {
        i + degree + 1 < knots.len()
            && knots[i] <= range[1]
            && range[0] <= knots[i + degree + 1]
            && i < count
    };
    points_bounds(
        surface
            .control_points
            .iter()
            .enumerate()
            .flat_map(|(i, row)| {
                let surface = &*surface;
                let rectangle = rectangle;
                row.iter()
                    .enumerate()
                    .filter(move |(j, _)| {
                        overlap(
                            surface.degree_u,
                            &surface.knots_u,
                            surface.control_points.len(),
                            rectangle[0],
                            i,
                        ) && overlap(
                            surface.degree_v,
                            &surface.knots_v,
                            surface.control_points[0].len(),
                            rectangle[1],
                            *j,
                        )
                    })
                    .map(|(_, point)| point)
            }),
    )
}

/// Orthonormal Frenet data and scalar curvature for a regular non-straight jet.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveFrame {
    pub parameter: f64,
    pub origin: [f64; 3],
    pub tangent: [f64; 3],
    pub normal: [f64; 3],
    pub binormal: [f64; 3],
    pub curvature: f64,
}
fn frame_at(curve: &Curve, u: f64) -> Result<CurveFrame> {
    let d = curve3(curve, u, 2)?;
    let a = [d[1][0], d[1][1], d[1][2]];
    let b = [d[2][0], d[2][1], d[2][2]];
    let speed = norm3(a);
    numeric(
        speed > 0. && speed.is_finite(),
        "Frenet frame requires nonzero speed",
    )?;
    let tangent = mul3(a, 1. / speed);
    let bino_raw = cross(a, b);
    let turn = norm3(bino_raw);
    numeric(
        turn > 0. && turn.is_finite(),
        "Frenet frame requires nonzero curvature",
    )?;
    let binormal = mul3(bino_raw, 1. / turn);
    let normal = cross(binormal, tangent);
    Ok(CurveFrame {
        parameter: u,
        origin: [d[0][0], d[0][1], d[0][2]],
        tangent,
        normal,
        binormal,
        curvature: turn / speed.powi(3),
    })
}

/// 7. Compute both natural-domain endpoint frames with their one-sided jets.
pub fn curve_endpoint_frames(curve: &Curve) -> Result<[CurveFrame; 2]> {
    curve.validate()?;
    let [a, b] = curve.domain();
    Ok([frame_at(curve, a)?, frame_at(curve, b)?])
}

/// 8. Compute a Frenet frame at every nonempty span midpoint.
pub fn curve_span_frames(curve: &Curve) -> Result<Vec<CurveFrame>> {
    curve.validate()?;
    curve_span_domains(curve)
        .iter()
        .map(|&(_, [a, b])| frame_at(curve, a + (b - a) * 0.5))
        .collect()
}

/// Orthonormal oriented tangent plane and its implicit offset `n·x = offset`.
#[derive(Clone, Debug, PartialEq)]
pub struct TangentPlane {
    pub origin: [f64; 3],
    pub tangent_u: [f64; 3],
    pub tangent_v: [f64; 3],
    pub normal: [f64; 3],
    pub offset: f64,
    pub area_element: f64,
}

fn regular_parts(e: &SurfaceEvaluation) -> Result<([f64; 3], [f64; 3], [f64; 3], f64)> {
    let (u, v) = e
        .first_derivatives()
        .ok_or_else(|| crate::input("Surface query requires first derivatives"))?;
    let n = unit(
        cross(u, v),
        "Surface query requires a regular tangent plane",
    )?;
    let area = norm3(cross(u, v));
    Ok((u, v, n, area))
}

/// 9. Return an orthonormal tangent-plane chart, preserving `Su × Sv` orientation.
pub fn surface_tangent_plane(surface: &Surface, uv: [f64; 2]) -> Result<TangentPlane> {
    let e = surface.evaluate(uv[0], uv[1])?;
    let (u, _, n, area) = regular_parts(&e)?;
    let a = unit(u, "Surface query requires a nonzero U tangent")?;
    let b = unit(cross(n, a), "Surface query requires independent tangents")?;
    Ok(TangentPlane {
        origin: e.point,
        tangent_u: a,
        tangent_v: b,
        normal: n,
        offset: dot3(n, e.point),
        area_element: area,
    })
}

/// First and second fundamental forms in UV coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct FundamentalForms {
    pub first: [[f64; 2]; 2],
    pub second: [[f64; 2]; 2],
    pub normal: [f64; 3],
    pub metric_determinant: f64,
}
fn forms_at(surface: &Surface, uv: [f64; 2]) -> Result<FundamentalForms> {
    let e = surface.evaluate(uv[0], uv[1])?;
    let (u, v, n, area) = regular_parts(&e)?;
    let (uu, uv2, vv) = e
        .second_derivatives()
        .ok_or_else(|| crate::input("Fundamental forms require second derivatives"))?;
    Ok(FundamentalForms {
        first: [[dot3(u, u), dot3(u, v)], [dot3(u, v), dot3(v, v)]],
        second: [[dot3(n, uu), dot3(n, uv2)], [dot3(n, uv2), dot3(n, vv)]],
        normal: n,
        metric_determinant: area * area,
    })
}

/// 10. Evaluate both fundamental forms without reducing them to K/H.
pub fn surface_fundamental_forms(surface: &Surface, uv: [f64; 2]) -> Result<FundamentalForms> {
    forms_at(surface, uv)
}

/// 11. Normal curvature in a UV tangent direction `(du,dv)`; direction need not be unit.
pub fn surface_normal_curvature(
    surface: &Surface,
    uv: [f64; 2],
    direction: [f64; 2],
) -> Result<f64> {
    let f = forms_at(surface, uv)?;
    let q = |m: [[f64; 2]; 2]| {
        m[0][0] * direction[0] * direction[0]
            + 2. * m[0][1] * direction[0] * direction[1]
            + m[1][1] * direction[1] * direction[1]
    };
    let denominator = q(f.first);
    numeric(
        denominator > 0.,
        "Normal curvature requires a nonzero tangent direction",
    )?;
    Ok(q(f.second) / denominator)
}

/// Differential measures of the composed spatial path `S(p(t))`.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveOnSurfaceMeasures {
    pub parameters: [f64; 2],
    pub point: [f64; 3],
    pub tangent: [f64; 3],
    pub speed: f64,
    pub normal_curvature: f64,
    pub geodesic_curvature: f64,
    pub curvature: f64,
    pub area_stretch: f64,
}

/// 12. Decompose a p-curve's curvature into normal and geodesic components.
pub fn curve_on_surface_measures(
    surface: &Surface,
    pcurve: &Curve,
    t: f64,
) -> Result<CurveOnSurfaceMeasures> {
    pcurve.validate()?;
    check(
        pcurve.control_points[0].len() == 2,
        "Curve-on-surface measures require a 2D p-curve",
    )?;
    let p = pcurve.derivatives(t, 2)?;
    let uv = [p[0][0], p[0][1]];
    let velocity = [p[1][0], p[1][1]];
    let acceleration = [p[2][0], p[2][1]];
    let e = surface.evaluate(uv[0], uv[1])?;
    let (su, sv, n, area) = regular_parts(&e)?;
    let (suu, suv, svv) = e
        .second_derivatives()
        .ok_or_else(|| crate::input("Curve-on-surface measures require second derivatives"))?;
    let first = add3(mul3(su, velocity[0]), mul3(sv, velocity[1]));
    let second = add3(
        add3(mul3(su, acceleration[0]), mul3(sv, acceleration[1])),
        add3(
            add3(
                mul3(suu, velocity[0] * velocity[0]),
                mul3(suv, 2. * velocity[0] * velocity[1]),
            ),
            mul3(svv, velocity[1] * velocity[1]),
        ),
    );
    let speed = norm3(first);
    numeric(
        speed > 0.,
        "Curve-on-surface measures require nonzero spatial speed",
    )?;
    let kn = dot3(second, n) / (speed * speed);
    let geodesic_vector = cross(n, first);
    let kg = dot3(second, geodesic_vector) / (norm3(geodesic_vector) * speed * speed);
    let curvature = norm3(cross(first, second)) / speed.powi(3);
    numeric(
        (kn * kn + kg * kg - curvature * curvature).abs() <= 1e-8 * (1. + curvature * curvature),
        "Curve-on-surface curvature decomposition lost numerical consistency",
    )?;
    let uv_speed = (velocity[0] * velocity[0] + velocity[1] * velocity[1]).sqrt();
    Ok(CurveOnSurfaceMeasures {
        parameters: uv,
        point: e.point,
        tangent: mul3(first, 1. / speed),
        speed,
        normal_curvature: kn,
        geodesic_curvature: kg,
        curvature,
        area_stretch: if uv_speed > 0. {
            speed / uv_speed
        } else {
            area * 0.
        },
    })
}

/// Local UV-to-XYZ linear map and its metric inverse data.
#[derive(Clone, Debug, PartialEq)]
pub struct UvJacobian {
    pub matrix: [[f64; 2]; 3],
    pub gram: [[f64; 2]; 2],
    pub gram_inverse: [[f64; 2]; 2],
    pub determinant: f64,
    pub frobenius_norm: f64,
}
fn jacobian_at(surface: &Surface, uv: [f64; 2]) -> Result<UvJacobian> {
    let e = surface.evaluate(uv[0], uv[1])?;
    let (u, v, _, area) = regular_parts(&e)?;
    let gram = [[dot3(u, u), dot3(u, v)], [dot3(u, v), dot3(v, v)]];
    let d = area * area;
    Ok(UvJacobian {
        matrix: [[u[0], v[0]], [u[1], v[1]], [u[2], v[2]]],
        gram,
        gram_inverse: [
            [gram[1][1] / d, -gram[0][1] / d],
            [-gram[0][1] / d, gram[0][0] / d],
        ],
        determinant: d,
        frobenius_norm: (gram[0][0] + gram[1][1]).sqrt(),
    })
}

/// 13. Expose the full 3×2 UV Jacobian, Gram matrix and its inverse.
pub fn surface_uv_jacobian(surface: &Surface, uv: [f64; 2]) -> Result<UvJacobian> {
    jacobian_at(surface, uv)
}

/// Scale-aware singularity measurements; small condition/angle values are warnings.
#[derive(Clone, Debug, PartialEq)]
pub struct SingularityDiagnostics {
    pub area_element: f64,
    pub tangent_angle_sine: f64,
    pub speed_ratio: f64,
    pub metric_condition_number: f64,
    pub is_stationary: bool,
    pub is_near_singular: bool,
}

/// 14. Diagnose zero speed, angle collapse and anisotropic UV metric at a point.
pub fn surface_singularity_diagnostics(
    surface: &Surface,
    uv: [f64; 2],
    tolerance: f64,
) -> Result<SingularityDiagnostics> {
    check(
        tolerance.is_finite() && tolerance > 0.,
        "Singularity tolerance must be positive",
    )?;
    let e = surface.evaluate(uv[0], uv[1])?;
    let (u, v) = e
        .first_derivatives()
        .ok_or_else(|| crate::input("Singularity diagnostics require first derivatives"))?;
    let (a, b) = (norm3(u), norm3(v));
    let cross_norm = norm3(cross(u, v));
    let scale = (a * b).max(f64::MIN_POSITIVE);
    let sine = cross_norm / scale;
    let ratio = a.min(b) / a.max(b).max(f64::MIN_POSITIVE);
    let trace = a * a + b * b;
    let discriminant = (trace * trace - 4. * cross_norm * cross_norm)
        .max(0.)
        .sqrt();
    let largest = (trace + discriminant) * 0.5;
    let smallest = (trace - discriminant) * 0.5;
    let condition = if smallest > 0. {
        largest / smallest
    } else {
        f64::INFINITY
    };
    Ok(SingularityDiagnostics {
        area_element: cross_norm,
        tangent_angle_sine: sine,
        speed_ratio: ratio,
        metric_condition_number: condition,
        is_stationary: a == 0. || b == 0.,
        is_near_singular: sine <= tolerance || ratio <= tolerance,
    })
}

/// A periodic parameter with its chart value and integer winding number.
#[derive(Clone, Debug, PartialEq)]
pub struct PeriodicParameter {
    pub parameter: f64,
    pub winding: i64,
}
/// A periodic UV point in its reference chart, with per-axis cell indices.
#[derive(Clone, Debug, PartialEq)]
pub struct PeriodicChartPoint {
    pub uv: [f64; 2],
    pub cells: [i64; 2],
    pub normalized: [f64; 2],
}
fn unwrap_one(t: f64, domain: [f64; 2], periodic: bool) -> Result<PeriodicParameter> {
    check(periodic, "Periodic unwrapping requires a periodic axis")?;
    check(t.is_finite(), "Periodic parameter must be finite")?;
    let period = domain[1] - domain[0];
    let raw = (t - domain[0]) / period;
    let winding = raw.floor();
    check(
        winding >= i64::MIN as f64 && winding <= i64::MAX as f64,
        "Periodic winding exceeds i64",
    )?;
    let parameter = t - winding * period;
    Ok(PeriodicParameter {
        parameter,
        winding: winding as i64,
    })
}

/// 15. Map an arbitrary unwrapped curve parameter into its periodic base chart.
pub fn unwrap_periodic_curve_parameter(curve: &Curve, parameter: f64) -> Result<PeriodicParameter> {
    curve.validate()?;
    unwrap_one(parameter, curve.domain(), curve.periodic)
}

/// 16. Map an unwrapped UV point to a reference periodic chart and normalized coordinates.
pub fn periodic_surface_chart(surface: &Surface, uv: [f64; 2]) -> Result<PeriodicChartPoint> {
    surface.validate()?;
    let domain = surface_domains(surface);
    let chart_axis = |axis: usize, periodic: bool| {
        if periodic {
            unwrap_one(uv[axis], domain[axis], true)
        } else {
            check(
                uv[axis].is_finite() && domain[axis][0] <= uv[axis] && uv[axis] <= domain[axis][1],
                "Nonperiodic chart coordinate lies outside its domain",
            )?;
            Ok(PeriodicParameter {
                parameter: uv[axis],
                winding: 0,
            })
        }
    };
    let a = chart_axis(0, surface.periodic_u)?;
    let b = chart_axis(1, surface.periodic_v)?;
    Ok(PeriodicChartPoint {
        uv: [a.parameter, b.parameter],
        cells: [a.winding, b.winding],
        normalized: [
            (a.parameter - domain[0][0]) / (domain[0][1] - domain[0][0]),
            (b.parameter - domain[1][0]) / (domain[1][1] - domain[1][0]),
        ],
    })
}

/// An iso-curve together with its transverse surface frame at the anchor.
#[derive(Clone, Debug, PartialEq)]
pub struct IsoCurveFrame {
    pub curve: Curve,
    pub surface_point: [f64; 3],
    pub curve_tangent: [f64; 3],
    pub transverse_tangent: [f64; 3],
    pub surface_normal: [f64; 3],
}

/// 17. Extract an iso-curve and its spatial/transverse differential frame atomically.
pub fn iso_curve_frame(
    surface: &Surface,
    axis: Axis,
    parameter: f64,
    anchor: f64,
) -> Result<IsoCurveFrame> {
    let curve = surface.iso(axis, parameter)?;
    let uv = match axis {
        Axis::U => [parameter, anchor],
        Axis::V => [anchor, parameter],
    };
    let e = surface.evaluate(uv[0], uv[1])?;
    let (u, v, n, _) = regular_parts(&e)?;
    let (curve_tangent, transverse_tangent) = match axis {
        Axis::U => (unit(v, "Iso-curve has zero speed")?, u),
        Axis::V => (unit(u, "Iso-curve has zero speed")?, v),
    };
    Ok(IsoCurveFrame {
        curve,
        surface_point: e.point,
        curve_tangent,
        transverse_tangent,
        surface_normal: n,
    })
}

/// Checked numerical projection controls shared by curve and surface queries.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectionOptions {
    pub samples: usize,
    pub max_iterations: usize,
    pub rank: usize,
    pub tolerance: f64,
}
impl Default for ProjectionOptions {
    fn default() -> Self {
        Self {
            samples: 32,
            max_iterations: 24,
            rank: 3,
            tolerance: 1e-10,
        }
    }
}
fn check_projection(options: ProjectionOptions) -> Result<()> {
    check(
        (1..=1024).contains(&options.samples)
            && (1..=128).contains(&options.max_iterations)
            && (1..=32).contains(&options.rank)
            && options.tolerance.is_finite()
            && options.tolerance > 0.,
        "Projection options require bounded positive work and tolerance",
    )
}
/// One local curve projection candidate, not a global-nearest guarantee.
#[derive(Clone, Debug, PartialEq)]
pub struct CurveProjection {
    pub query_index: usize,
    pub parameter: f64,
    pub point: Vec<f64>,
    pub distance: f64,
    pub orthogonality: f64,
    pub converged: bool,
}
/// Ranked local candidates for every query point, grouped in input order.
#[derive(Clone, Debug, PartialEq)]
pub struct RankedCurveProjections {
    pub candidates: Vec<Vec<CurveProjection>>,
}

fn project_curve_one(
    curve: &Curve,
    query: &[f64],
    options: ProjectionOptions,
) -> Result<Vec<CurveProjection>> {
    let [a, b] = curve.domain();
    let mut seeds = Vec::new();
    for i in 0..=options.samples {
        let u = a + (b - a) * i as f64 / options.samples as f64;
        let p = curve.evaluate_validated(u)?.point;
        seeds.push((distance(&p, query)?, u));
    }
    seeds.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.total_cmp(&y.1)));
    let mut out = Vec::new();
    for &(_, seed) in seeds.iter().take(options.rank.max(1) * 2) {
        let mut u = seed;
        let mut converged = false;
        for _ in 0..options.max_iterations {
            let d = curve.derivatives(u, 2)?;
            let residual: Vec<f64> = d[0].iter().zip(query).map(|(x, q)| x - q).collect();
            let f = dot(&d[1], &residual);
            let df = dot(&d[2], &residual) + dot(&d[1], &d[1]);
            if !df.is_finite() || df.abs() <= f64::MIN_POSITIVE {
                break;
            }
            let next = (u - f / df).clamp(a, b);
            if (next - u).abs() <= options.tolerance * (b - a) {
                u = next;
                converged = true;
                break;
            }
            if next == u {
                break;
            }
            u = next;
        }
        let d = curve.derivatives(u, 2)?;
        let residual: Vec<f64> = d[0].iter().zip(query).map(|(x, q)| x - q).collect();
        let dist = dot(&residual, &residual).sqrt();
        let speed = dot(&d[1], &d[1]).sqrt();
        let orthogonality = if speed > 0. && dist > 0. {
            dot(&d[1], &residual).abs() / (speed * dist)
        } else {
            0.
        };
        converged |= orthogonality <= options.tolerance;
        if !out
            .iter()
            .any(|c: &CurveProjection| (c.parameter - u).abs() <= options.tolerance * (b - a))
        {
            out.push(CurveProjection {
                query_index: 0,
                parameter: u,
                point: d[0].clone(),
                distance: dist,
                orthogonality,
                converged,
            });
        }
    }
    out.sort_by(|x, y| {
        x.distance
            .total_cmp(&y.distance)
            .then(x.parameter.total_cmp(&y.parameter))
    });
    out.truncate(options.rank);
    Ok(out)
}

/// 18. Project many points onto a curve and retain ranked stationary candidates.
pub fn curve_ranked_projections(
    curve: &Curve,
    queries: &[Vec<f64>],
    options: ProjectionOptions,
) -> Result<RankedCurveProjections> {
    curve.validate()?;
    check_projection(options)?;
    check(
        queries.len() <= MAX_BATCH,
        "Curve projection batch exceeds 4096 points",
    )?;
    let mut all = Vec::with_capacity(queries.len());
    for (query_index, query) in queries.iter().enumerate() {
        check(
            query.len() == curve.control_points[0].len() && query.iter().all(|x| x.is_finite()),
            "Projection query dimension and finiteness mismatch",
        )?;
        let mut candidates = project_curve_one(curve, query, options)?;
        for candidate in &mut candidates {
            candidate.query_index = query_index;
        }
        all.push(candidates);
    }
    Ok(RankedCurveProjections { candidates: all })
}

/// One local UV projection candidate, not a global-nearest guarantee.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceProjection {
    pub query_index: usize,
    pub parameters: [f64; 2],
    pub point: [f64; 3],
    pub distance: f64,
    pub residual_norm: f64,
    pub converged: bool,
}
/// Ranked local UV candidates for every 3D query point.
#[derive(Clone, Debug, PartialEq)]
pub struct RankedSurfaceProjections {
    pub candidates: Vec<Vec<SurfaceProjection>>,
}
fn project_surface_one(
    surface: &Surface,
    query: [f64; 3],
    options: ProjectionOptions,
) -> Result<Vec<SurfaceProjection>> {
    let d = surface_domains(surface);
    let mut seeds = Vec::new();
    for i in 0..=options.samples {
        for j in 0..=options.samples {
            let uv = [
                d[0][0] + (d[0][1] - d[0][0]) * i as f64 / options.samples as f64,
                d[1][0] + (d[1][1] - d[1][0]) * j as f64 / options.samples as f64,
            ];
            seeds.push((
                distance(&surface.evaluate_validated(uv[0], uv[1])?.point, &query)?,
                uv,
            ));
        }
    }
    seeds.sort_by(|x, y| {
        x.0.total_cmp(&y.0)
            .then(x.1[0].total_cmp(&y.1[0]))
            .then(x.1[1].total_cmp(&y.1[1]))
    });
    let mut out = Vec::new();
    for &(_, seed) in seeds.iter().take(options.rank.max(1) * 2) {
        let mut uv = seed;
        let mut converged = false;
        for _ in 0..options.max_iterations {
            let jet = surface.derivatives(uv[0], uv[1], 2)?;
            let r = sub3(jet[0][0], query);
            let f = [dot3(jet[1][0], r), dot3(jet[0][1], r)];
            if norm3([f[0], f[1], 0.]) <= options.tolerance {
                converged = true;
                break;
            }
            let h = [
                [
                    dot3(jet[1][0], jet[1][0]) + dot3(jet[2][0], r),
                    dot3(jet[1][0], jet[0][1]) + dot3(jet[1][1], r),
                ],
                [
                    dot3(jet[1][0], jet[0][1]) + dot3(jet[1][1], r),
                    dot3(jet[0][1], jet[0][1]) + dot3(jet[0][2], r),
                ],
            ];
            let det = h[0][0] * h[1][1] - h[0][1] * h[1][0];
            if !det.is_finite() || det.abs() <= f64::MIN_POSITIVE {
                break;
            }
            let step = [
                (h[1][1] * f[0] - h[0][1] * f[1]) / det,
                (h[0][0] * f[1] - h[1][0] * f[0]) / det,
            ];
            let next = [
                (uv[0] - step[0]).clamp(d[0][0], d[0][1]),
                (uv[1] - step[1]).clamp(d[1][0], d[1][1]),
            ];
            let change = ((next[0] - uv[0]).abs() / (d[0][1] - d[0][0]))
                .max((next[1] - uv[1]).abs() / (d[1][1] - d[1][0]));
            uv = next;
            if change <= options.tolerance {
                converged = true;
                break;
            }
        }
        let jet = surface.derivatives(uv[0], uv[1], 1)?;
        let r = sub3(jet[0][0], query);
        let dist = norm3(r);
        let residual = [dot3(jet[1][0], r), dot3(jet[0][1], r)];
        let residual_norm = (residual[0] * residual[0] + residual[1] * residual[1]).sqrt();
        converged |= residual_norm <= options.tolerance;
        if !out.iter().any(|c: &SurfaceProjection| {
            (c.parameters[0] - uv[0]).abs() <= options.tolerance * (d[0][1] - d[0][0])
                && (c.parameters[1] - uv[1]).abs() <= options.tolerance * (d[1][1] - d[1][0])
        }) {
            out.push(SurfaceProjection {
                query_index: 0,
                parameters: uv,
                point: jet[0][0],
                distance: dist,
                residual_norm,
                converged,
            });
        }
    }
    out.sort_by(|x, y| {
        x.distance
            .total_cmp(&y.distance)
            .then(x.parameters[0].total_cmp(&y.parameters[0]))
            .then(x.parameters[1].total_cmp(&y.parameters[1]))
    });
    out.truncate(options.rank);
    Ok(out)
}

/// 19. Project many points onto a surface and retain ranked stationary candidates.
pub fn surface_ranked_projections(
    surface: &Surface,
    queries: &[[f64; 3]],
    options: ProjectionOptions,
) -> Result<RankedSurfaceProjections> {
    surface.validate()?;
    check_projection(options)?;
    check(
        queries.len() <= MAX_BATCH,
        "Surface projection batch exceeds 4096 points",
    )?;
    let mut all = Vec::with_capacity(queries.len());
    for (query_index, &query) in queries.iter().enumerate() {
        check(
            query.iter().all(|x| x.is_finite()),
            "Surface projection query must be finite",
        )?;
        let mut candidates = project_surface_one(surface, query, options)?;
        for candidate in &mut candidates {
            candidate.query_index = query_index;
        }
        all.push(candidates);
    }
    Ok(RankedSurfaceProjections { candidates: all })
}

/// Rigorous distance enclosure from a control-hull box and evaluated samples.
#[derive(Clone, Debug, PartialEq)]
pub struct DistanceCertificate {
    pub lower: f64,
    pub upper: f64,
    pub closest_sample: Vec<f64>,
    pub samples: usize,
}
fn box_lower(bounds: &Bounds, query: &[f64]) -> f64 {
    bounds
        .min
        .iter()
        .zip(&bounds.max)
        .zip(query)
        .map(|((&lo, &hi), &q)| {
            let d = if q < lo {
                lo - q
            } else if q > hi {
                q - hi
            } else {
                0.
            };
            d * d
        })
        .sum::<f64>()
        .sqrt()
}
fn hull_certificate<F>(
    bounds: Bounds,
    query: &[f64],
    samples: usize,
    eval: F,
) -> Result<DistanceCertificate>
where
    F: Fn(usize) -> Result<Vec<f64>>,
{
    let mut upper = f64::INFINITY;
    let mut closest_sample = Vec::new();
    for i in 0..=samples {
        let p = eval(i)?;
        let d = distance(&p, query)?;
        if d < upper {
            upper = d;
            closest_sample = p;
        }
    }
    let lower = box_lower(&bounds, query).min(upper);
    numeric(
        lower.is_finite() && upper.is_finite(),
        "Distance certificate is not finite",
    )?;
    Ok(DistanceCertificate {
        lower,
        upper,
        closest_sample,
        samples: samples + 1,
    })
}

/// 20. Certify a global curve distance interval without solving nearest-point problems.
pub fn curve_distance_certificate(
    curve: &Curve,
    query: &[f64],
    samples: usize,
) -> Result<DistanceCertificate> {
    curve.validate()?;
    check(
        query.len() == curve.control_points[0].len() && query.iter().all(|x| x.is_finite()),
        "Distance query dimension and finiteness mismatch",
    )?;
    check(
        (1..=4096).contains(&samples),
        "Distance certificate samples must be in 1..4096",
    )?;
    let [a, b] = curve.domain();
    hull_certificate(curve.bounds()?, query, samples, |i| {
        curve
            .evaluate_validated(a + (b - a) * i as f64 / samples as f64)
            .map(|e| e.point)
    })
}

/// 21. Certify a global surface distance interval using its positive-weight hull.
pub fn surface_distance_certificate(
    surface: &Surface,
    query: [f64; 3],
    samples: [usize; 2],
) -> Result<DistanceCertificate> {
    surface.validate()?;
    check(
        query.iter().all(|x| x.is_finite()),
        "Distance query must be finite",
    )?;
    check(
        samples.iter().all(|&n| (1..=128).contains(&n)),
        "Surface distance samples per axis must be in 1..128",
    )?;
    let d = surface_domains(surface);
    let count = samples[0] * samples[1] + samples[0] + samples[1];
    hull_certificate(surface.bounds()?, &query, count, |linear| {
        let j = linear % (samples[1] + 1);
        let i = linear / (samples[1] + 1);
        let uv = [
            d[0][0] + (d[0][1] - d[0][0]) * i as f64 / samples[0] as f64,
            d[1][0] + (d[1][1] - d[1][0]) * j as f64 / samples[1] as f64,
        ];
        Ok(surface.evaluate_validated(uv[0], uv[1])?.point.to_vec())
    })
}

/// Adaptive polyline sampling with per-interval midpoint/chord diagnostics.
#[derive(Clone, Debug, PartialEq)]
pub struct AdaptiveCurveSampling {
    pub parameters: Vec<f64>,
    pub points: Vec<Vec<f64>>,
    pub max_midpoint_chord_error: f64,
    pub max_curvature: f64,
    pub split_intervals: usize,
    pub unresolved_intervals: usize,
}
fn adaptive_recurse(
    curve: &Curve,
    a: f64,
    b: f64,
    pa: Vec<f64>,
    pb: Vec<f64>,
    tolerance: f64,
    depth: usize,
    max_depth: usize,
    out: &mut AdaptiveCurveSampling,
) -> Result<()> {
    let mid = a + (b - a) * 0.5;
    let pm = curve.evaluate_validated(mid)?.point;
    let chord = pa
        .iter()
        .zip(&pb)
        .map(|(x, y)| (x + y) * 0.5)
        .collect::<Vec<_>>();
    let error = distance(&pm, &chord)?;
    out.max_midpoint_chord_error = out.max_midpoint_chord_error.max(error);
    let d = curve.derivatives(mid, 2)?;
    let speed = dot(&d[1], &d[1]).sqrt();
    let k = if speed > 0. {
        let mut c = [0.; 3];
        for axis in 0..3 {
            let i = (axis + 1) % 3;
            let j = (axis + 2) % 3;
            let x = *d[1].get(i).unwrap_or(&0.);
            let y = *d[1].get(j).unwrap_or(&0.);
            let xx = *d[2].get(i).unwrap_or(&0.);
            let yy = *d[2].get(j).unwrap_or(&0.);
            c[axis] = x * yy - y * xx;
        }
        norm3(c) / speed.powi(3)
    } else {
        f64::INFINITY
    };
    out.max_curvature = out.max_curvature.max(k);
    if error > tolerance && depth < max_depth {
        out.split_intervals += 1;
        adaptive_recurse(
            curve,
            a,
            mid,
            pa,
            pm.clone(),
            tolerance,
            depth + 1,
            max_depth,
            out,
        )?;
        adaptive_recurse(curve, mid, b, pm, pb, tolerance, depth + 1, max_depth, out)?;
    } else {
        if error > tolerance {
            out.unresolved_intervals += 1;
        }
        out.parameters.push(b);
        out.points.push(pb);
    }
    Ok(())
}

/// 22. Adaptively sample a curve by midpoint/chord error and expose curvature diagnostics.
pub fn curve_adaptive_sampling(
    curve: &Curve,
    tolerance: f64,
    max_depth: usize,
) -> Result<AdaptiveCurveSampling> {
    curve.validate()?;
    check(
        tolerance.is_finite() && tolerance > 0. && max_depth <= 16,
        "Adaptive sampling needs positive tolerance and depth <= 16",
    )?;
    let [a, b] = curve.domain();
    let pa = curve.evaluate_validated(a)?.point;
    let pb = curve.evaluate_validated(b)?.point;
    let mut out = AdaptiveCurveSampling {
        parameters: vec![a],
        points: vec![pa.clone()],
        max_midpoint_chord_error: 0.,
        max_curvature: 0.,
        split_intervals: 0,
        unresolved_intervals: 0,
    };
    adaptive_recurse(curve, a, b, pa, pb, tolerance, 0, max_depth, &mut out)?;
    Ok(out)
}

/// Sampled scalar range with its witnesses; not a global extremum certificate.
#[derive(Clone, Debug, PartialEq)]
pub struct SampledRange {
    pub minimum: f64,
    pub maximum: f64,
    pub minimum_parameter: Vec<f64>,
    pub maximum_parameter: Vec<f64>,
    pub samples: usize,
}
fn update_range(range: &mut Option<SampledRange>, value: f64, parameter: Vec<f64>) {
    match range {
        None => {
            *range = Some(SampledRange {
                minimum: value,
                maximum: value,
                minimum_parameter: parameter.clone(),
                maximum_parameter: parameter,
                samples: 1,
            })
        }
        Some(r) => {
            r.samples += 1;
            if value < r.minimum {
                r.minimum = value;
                r.minimum_parameter = parameter.clone();
            }
            if value > r.maximum {
                r.maximum = value;
                r.maximum_parameter = parameter;
            }
        }
    }
}

/// 23. Sample unsigned curve curvature per nonempty span, preserving jump boundaries.
pub fn curve_sampled_curvature_range(
    curve: &Curve,
    samples_per_span: usize,
) -> Result<SampledRange> {
    curve.validate()?;
    check(
        (1..=1024).contains(&samples_per_span),
        "Curvature samples per span must be in 1..1024",
    )?;
    let mut range = None;
    for (_, [a, b]) in curve_span_domains(curve) {
        for i in 0..samples_per_span {
            let u = a + (b - a) * (i as f64 + 0.5) / samples_per_span as f64;
            let d = curve3(curve, u, 2)?;
            let p = [d[1][0], d[1][1], d[1][2]];
            let q = [d[2][0], d[2][1], d[2][2]];
            let speed = norm3(p);
            numeric(speed > 0., "Sampled curvature requires nonzero speed")?;
            update_range(&mut range, norm3(cross(p, q)) / speed.powi(3), vec![u]);
        }
    }
    range.ok_or_else(|| crate::input("Curvature sampling found no nonempty spans"))
}

/// 24. Sample Gaussian and mean-curvature envelopes on a checked UV grid.
pub fn surface_sampled_curvature_ranges(
    surface: &Surface,
    samples: [usize; 2],
) -> Result<[SampledRange; 2]> {
    surface.validate()?;
    check(
        samples.iter().all(|&n| (1..=128).contains(&n)),
        "Surface curvature samples per axis must be in 1..128",
    )?;
    let d = surface_domains(surface);
    let mut gaussian = None;
    let mut mean = None;
    for i in 0..samples[0] {
        for j in 0..samples[1] {
            let uv = [
                d[0][0] + (d[0][1] - d[0][0]) * (i as f64 + 0.5) / samples[0] as f64,
                d[1][0] + (d[1][1] - d[1][0]) * (j as f64 + 0.5) / samples[1] as f64,
            ];
            let e = surface.evaluate_validated(uv[0], uv[1])?;
            let (k, h) = e.curvatures().ok_or_else(|| {
                crate::input("Sampled surface curvature requires a regular C2 jet")
            })?;
            update_range(&mut gaussian, k, uv.to_vec());
            update_range(&mut mean, h, uv.to_vec());
        }
    }
    Ok([
        gaussian.ok_or_else(|| crate::input("Gaussian curvature grid is empty"))?,
        mean.ok_or_else(|| crate::input("Mean curvature grid is empty"))?,
    ])
}

/// Geometric validity/quality facts in addition to structural `Surface::validate`.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceQualityReport {
    pub samples: usize,
    pub singular_samples: usize,
    pub minimum_area_element: f64,
    pub maximum_metric_condition: f64,
    pub minimum_tangent_angle_sine: f64,
    pub weight_ratio: f64,
    pub periodic_seam_position_errors: [Option<f64>; 2],
    pub periodic_seam_tangent_errors: [Option<f64>; 2],
}

/// 25. Audit sampled regularity, conditioning, weights and periodic seam derivatives.
pub fn surface_quality_report(
    surface: &Surface,
    samples: [usize; 2],
    tolerance: f64,
) -> Result<SurfaceQualityReport> {
    surface.validate()?;
    check(
        samples.iter().all(|&n| (1..=128).contains(&n)),
        "Surface quality samples per axis must be in 1..128",
    )?;
    check(
        tolerance.is_finite() && tolerance > 0.,
        "Surface quality tolerance must be positive",
    )?;
    let d = surface_domains(surface);
    let mut report = SurfaceQualityReport {
        samples: 0,
        singular_samples: 0,
        minimum_area_element: f64::INFINITY,
        maximum_metric_condition: 0.,
        minimum_tangent_angle_sine: f64::INFINITY,
        weight_ratio: surface.weights.iter().flatten().copied().fold(0., f64::max)
            / surface
                .weights
                .iter()
                .flatten()
                .copied()
                .fold(f64::INFINITY, f64::min),
        periodic_seam_position_errors: [None; 2],
        periodic_seam_tangent_errors: [None; 2],
    };
    for i in 0..samples[0] {
        for j in 0..samples[1] {
            let uv = [
                d[0][0] + (d[0][1] - d[0][0]) * (i as f64 + 0.5) / samples[0] as f64,
                d[1][0] + (d[1][1] - d[1][0]) * (j as f64 + 0.5) / samples[1] as f64,
            ];
            let q = surface_singularity_diagnostics(surface, uv, tolerance)?;
            report.samples += 1;
            report.singular_samples += usize::from(q.is_near_singular);
            report.minimum_area_element = report.minimum_area_element.min(q.area_element);
            report.maximum_metric_condition = report
                .maximum_metric_condition
                .max(q.metric_condition_number);
            report.minimum_tangent_angle_sine =
                report.minimum_tangent_angle_sine.min(q.tangent_angle_sine);
        }
    }
    for axis in 0..2 {
        let periodic = if axis == 0 {
            surface.periodic_u
        } else {
            surface.periodic_v
        };
        if periodic {
            let mut a = [d[0][0], d[1][0]];
            let mut b = [d[0][1], d[1][1]];
            if axis == 1 {
                a[0] = d[0][0] + (d[0][1] - d[0][0]) * 0.5;
                b[0] = a[0];
            } else {
                a[1] = d[1][0] + (d[1][1] - d[1][0]) * 0.5;
                b[1] = a[1];
            }
            let ea = surface.derivatives(a[0], a[1], 1)?;
            let eb = surface.derivatives(b[0], b[1], 1)?;
            report.periodic_seam_position_errors[axis] = Some(distance(&ea[0][0], &eb[0][0])?);
            let da = if axis == 0 { ea[1][0] } else { ea[0][1] };
            let db = if axis == 0 { eb[1][0] } else { eb[0][1] };
            report.periodic_seam_tangent_errors[axis] = Some(norm3(sub3(da, db)));
        }
    }
    Ok(report)
}
