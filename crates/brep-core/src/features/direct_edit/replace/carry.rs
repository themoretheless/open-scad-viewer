//! The image of a curve or a surface when each of its points moves by a rule,
//! in the parameters it already has. The image is sought in the same rational
//! basis: a parallel surface of a plane, cylinder, cone, sphere or torus lies
//! there, so nothing is lost. Other images get more knots until they fit.
use super::*;
use nurbs_core::curve::basis;
use nurbs_core::surface::Axis as SurfaceAxis;

type V3 = [f64; 3];

/// Control points along one parameter that an image may need. A longer curve
/// may double its own.
const CONTROLS: usize = 96;
/// A basis that did not hold the image is raised to this degree first: the
/// error of a fit then falls with the sixth power of the knot distance.
const DEGREE: usize = 5;
/// Checks inside each knot span, away from the interpolated points.
const CHECKS: [f64; 3] = [0.21, 0.5, 0.83];

fn refused(message: impl Into<String>) -> Error {
    error(REPLACE_UNSUPPORTED, message)
}

/// Points of interpolation: one for each control point.
fn nodes(degree: usize, knots: &[f64], count: usize) -> Vec<f64> {
    let [a, b] = [knots[degree], knots[count]];
    (0..count)
        .map(|i| {
            let mean = knots[i + 1..=i + degree].iter().sum::<f64>() / degree as f64;
            mean.clamp(a, b)
        })
        .collect()
}

/// The matrix of basis values at the nodes, decomposed in place.
struct Interpolation {
    lu: Vec<Vec<f64>>,
    order: Vec<usize>,
}

impl Interpolation {
    fn new(degree: usize, knots: &[f64], nodes: &[f64]) -> Result<Self> {
        let n = nodes.len();
        let mut lu = nodes
            .iter()
            .map(|&t| Ok(basis(degree, knots, n, t, false)?.basis))
            .collect::<Result<Vec<_>>>()?;
        let mut order: Vec<usize> = (0..n).collect();
        for k in 0..n {
            let pivot = (k..n)
                .max_by(|&i, &j| lu[i][k].abs().total_cmp(&lu[j][k].abs()))
                .unwrap_or(k);
            if lu[pivot][k].abs() < 1e-9 {
                return Err(refused("The knots of a carrier cannot be interpolated"));
            }
            lu.swap(k, pivot);
            order.swap(k, pivot);
            for i in k + 1..n {
                let factor = lu[i][k] / lu[k][k];
                if factor == 0. {
                    continue;
                }
                for j in k + 1..n {
                    lu[i][j] -= factor * lu[k][j];
                }
                lu[i][k] = factor;
            }
        }
        Ok(Self { lu, order })
    }

    fn solve(&self, values: &[V3]) -> Vec<V3> {
        let mut x: Vec<V3> = self.order.iter().map(|&i| values[i]).collect();
        for i in 0..x.len() {
            for j in 0..i {
                x[i] = sub(x[i], mul(x[j], self.lu[i][j]));
            }
        }
        for i in (0..x.len()).rev() {
            for j in i + 1..x.len() {
                x[i] = sub(x[i], mul(x[j], self.lu[i][j]));
            }
            x[i] = mul(x[i], 1. / self.lu[i][i]);
        }
        x
    }
}

/// Parameters between the nodes of the spans of a knot vector, by span.
fn checks(knots: &[f64], [a, b]: [f64; 2]) -> Vec<[f64; 3]> {
    knots
        .windows(2)
        .filter(|w| w[0] < w[1] && w[0] >= a && w[1] <= b)
        .map(|w| CHECKS.map(|s| w[0] + (w[1] - w[0]) * s))
        .collect()
}

fn middles(checks: &[[f64; 3]], bad: &BTreeSet<usize>) -> Vec<f64> {
    bad.iter().map(|&i| checks[i][1]).collect()
}

/// The curve through `image(t)` for every parameter of `curve`.
pub(super) fn carry_curve(
    curve: &Curve,
    tolerance: f64,
    guard: &mut BudgetGuard,
    image: &dyn Fn(f64) -> Result<V3>,
) -> Result<Curve> {
    let most = CONTROLS.max(2 * curve.control_points.len());
    let mut out = curve.clone();
    while out.control_points.len() <= most {
        guard.tick()?;
        let count = out.control_points.len();
        let nodes = nodes(out.degree, &out.knots, count);
        let mut values = Vec::with_capacity(count);
        for &t in &nodes {
            let row = basis(out.degree, &out.knots, count, t, false)?.basis;
            let weight: f64 = row.iter().zip(&out.weights).map(|(b, w)| b * w).sum();
            values.push(mul(image(t)?, weight));
        }
        let net = Interpolation::new(out.degree, &out.knots, &nodes)?.solve(&values);
        for ((p, x), w) in out.control_points.iter_mut().zip(net).zip(&out.weights) {
            *p = mul(x, 1. / w).to_vec();
        }
        let checks = checks(&out.knots, out.domain());
        let sampler = CurveSampler::new(&out)?;
        let mut bad = BTreeSet::new();
        for (i, span) in checks.iter().enumerate() {
            for &t in span {
                if dist(sampler.point3(t)?, image(t)?) > tolerance {
                    bad.insert(i);
                }
            }
        }
        if bad.is_empty() {
            return Ok(out);
        }
        if out.degree < DEGREE {
            out = out.elevate(DEGREE)?;
            continue;
        }
        for t in middles(&checks, &bad) {
            out = out.insert(t, 1)?;
        }
    }
    Err(refused(format!(
        "A moved edge needs more than {most} control points to stay within {tolerance} mm"
    )))
}

/// The surface through `image(point, normal)` for every point of `surface`,
/// with the largest distance measured between them.
pub(super) fn carry_surface(
    surface: &Surface,
    tolerance: f64,
    guard: &mut BudgetGuard,
    image: &dyn Fn(V3, V3) -> V3,
) -> Result<(Surface, f64)> {
    if surface.periodic_u || surface.periodic_v {
        return Err(refused("A periodic carrier cannot be moved face by face"));
    }
    // Knots go into the source, whose shape they leave as it is.
    let mut from = surface.clone();
    loop {
        let sizes = [from.control_points.len(), from.control_points[0].len()];
        if sizes.iter().any(|&n| n > CONTROLS) {
            return Err(refused(format!(
                "A moved surface needs more than {CONTROLS} control points to stay within {tolerance} mm"
            )));
        }
        let out = interpolate(&from, guard, image)?;
        let spans = [
            checks(&from.knots_u, section::domains(&from)[0]),
            checks(&from.knots_v, section::domains(&from)[1]),
        ];
        let mut worst = 0f64;
        let mut bad = [BTreeSet::new(), BTreeSet::new()];
        for (i, us) in spans[0].iter().enumerate() {
            for (j, vs) in spans[1].iter().enumerate() {
                guard.tick()?;
                for (u, v) in us.iter().flat_map(|&u| vs.iter().map(move |&v| (u, v))) {
                    let (point, normal) = site(&from, [u, v])?;
                    let (moved, facing) = site(&out, [u, v])?;
                    if dot(normal, facing) <= 0.5 || turned_over(&from, &out, [u, v], normal)? {
                        return Err(refused(
                            "The surface folds over itself at this distance; its radius of curvature is smaller",
                        ));
                    }
                    let off = dist(moved, image(point, normal));
                    worst = worst.max(off);
                    if off > tolerance {
                        bad[0].insert(i);
                        bad[1].insert(j);
                    }
                }
            }
        }
        if bad[0].is_empty() {
            return Ok((out, worst));
        }
        if from.degree_u.min(from.degree_v) < DEGREE {
            for axis in [SurfaceAxis::U, SurfaceAxis::V] {
                from = from.edit_axis(axis, |c| c.elevate(c.degree.max(DEGREE)))?;
            }
            continue;
        }
        for (axis, (spans, bad)) in [SurfaceAxis::U, SurfaceAxis::V]
            .into_iter()
            .zip(spans.iter().zip(&bad))
        {
            let new = middles(spans, bad);
            from = from.edit_axis(axis, |c| {
                new.iter().try_fold(c.clone(), |c, &t| c.insert(t, 1))
            })?;
        }
    }
}

fn interpolate(
    from: &Surface,
    guard: &mut BudgetGuard,
    image: &dyn Fn(V3, V3) -> V3,
) -> Result<Surface> {
    let (nu, nv) = (from.control_points.len(), from.control_points[0].len());
    let us = nodes(from.degree_u, &from.knots_u, nu);
    let vs = nodes(from.degree_v, &from.knots_v, nv);
    let rows = |degree, knots: &[f64], nodes: &[f64]| {
        nodes
            .iter()
            .map(|&t| Ok(basis(degree, knots, nodes.len(), t, false)?.basis))
            .collect::<Result<Vec<_>>>()
    };
    let bu = rows(from.degree_u, &from.knots_u, &us)?;
    let bv = rows(from.degree_v, &from.knots_v, &vs)?;
    let [along_u, along_v] = [
        Interpolation::new(from.degree_u, &from.knots_u, &us)?,
        Interpolation::new(from.degree_v, &from.knots_v, &vs)?,
    ];
    let mut net = Vec::with_capacity(nu);
    for (i, &u) in us.iter().enumerate() {
        guard.tick()?;
        let mut line = Vec::with_capacity(nv);
        for (j, &v) in vs.iter().enumerate() {
            let weight: f64 = (from.weights.iter().zip(&bu[i]))
                .map(|(w, b)| b * w.iter().zip(&bv[j]).map(|(w, b)| w * b).sum::<f64>())
                .sum();
            let (point, normal) = site(from, [u, v])?;
            line.push(mul(image(point, normal), weight));
        }
        net.push(along_v.solve(&line));
    }
    let mut out = from.clone();
    for j in 0..nv {
        let column: Vec<V3> = net.iter().map(|line| line[j]).collect();
        for (i, x) in along_u.solve(&column).into_iter().enumerate() {
            out.control_points[i][j] = mul(x, 1. / out.weights[i][j]).to_vec();
        }
    }
    out.validate()?;
    Ok(out)
}

/// Whether the surface has passed its own center: both directions run backwards then,
/// so that the normal is the old one.
fn turned_over(from: &Surface, out: &Surface, [u, v]: [f64; 2], normal: V3) -> Result<bool> {
    let [old, new] = [from, out].map(|s| s.evaluate_validated(u, v));
    let (old, new) = (old?, new?);
    let (Some((u0, v0)), Some((u1, v1))) = (old.first_derivatives(), new.first_derivatives())
    else {
        return Ok(false);
    };
    let across = |a: V3, b: V3| dot(cross(a, b), normal);
    // The trace of the map from the old tangents to the new ones, over a positive area.
    Ok((across(u1, v0) + across(u0, v1)) * across(u0, v0) < 0.)
}

/// Point and unit normal. At a pole and at a full knot, where the surface has
/// no derivatives of its own, the normal follows from those right beside.
pub(super) fn site(surface: &Surface, [u, v]: [f64; 2]) -> Result<(V3, V3)> {
    // An authored trim may pass the edge of a patch by a rounding error.
    let [du, dv] = section::domains(surface);
    let (u, v) = (u.clamp(du[0], du[1]), v.clamp(dv[0], dv[1]));
    let here = surface.evaluate_validated(u, v)?;
    if let Some(normal) = here.unit_normal() {
        return Ok((here.point, normal));
    }
    // Two places with their shares: on both sides, or going on from one side to the end.
    let places = |x: f64, [a, b]: [f64; 2]| {
        let h = 1e-7 * (b - a);
        if x - h < a {
            [(x + h, 2.), (x + 2. * h, -1.)]
        } else if x + h > b {
            [(x - h, 2.), (x - 2. * h, -1.)]
        } else {
            [(x + h, 0.5), (x - h, 0.5)]
        }
    };
    let (us, vs) = (places(u, du), places(v, dv));
    let beside = |u: f64, v: f64| -> Result<V3> {
        (surface.evaluate_validated(u, v)?.unit_normal())
            .ok_or_else(|| refused("A carrier has no normal at one of its points"))
    };
    let first = beside(us[0].0, vs[0].0)?;
    let mut sum = [0.; 3];
    for (u, a) in us {
        for (v, b) in vs {
            match beside(u, v) {
                Ok(normal) if dist(normal, first) < 1e-4 => sum = add(sum, mul(normal, a * b)),
                // A crease has two normals: the first side counts.
                _ => return Ok((here.point, first)),
            }
        }
    }
    Ok((here.point, mul(sum, 1. / norm(sum))))
}

pub(super) fn class_name(class: SurfaceClass) -> &'static str {
    match class {
        SurfaceClass::Plane => "plane",
        SurfaceClass::Cylinder => "cylinder",
        SurfaceClass::Cone => "cone",
        SurfaceClass::Sphere => "sphere",
        SurfaceClass::Torus => "torus",
        _ => "surface",
    }
}
