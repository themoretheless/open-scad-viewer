//! Exact predicates for the finite affine × affine matrix. All classification
//! and clipping use the original binary64 values lifted to rationals. A small
//! distance or angle cannot turn two separate carriers into a common face.
use super::*;
use num_rational::BigRational as Q;
use num_traits::{Signed, ToPrimitive, Zero};
use nurbs_core::surface_injectivity::ExactAffineChart;

type Pair = [[Q; 2]; 2];
type Output = SurfaceSurfaceComponent;

fn plane(chart: &ExactAffineChart) -> Option<Plane> {
    let (normal, offset) = chart.scaled_equation()?;
    Plane { normal, offset }.normalized().ok()
}

fn mix(a: &Pair, b: &Pair, t: &Q) -> Pair {
    std::array::from_fn(|i| std::array::from_fn(|j| &a[i][j] + (&b[i][j] - &a[i][j]) * t))
}

/// A cyclic point list can degenerate to a segment, a vertex, or the empty
/// set. Intersect both incident edges before removing repeated endpoints.
fn clip(vertices: &[Pair], residual: impl Fn(&Pair) -> Q, equality: bool) -> Vec<Pair> {
    let mut out = vec![];
    for (a, b) in vertices.iter().zip(vertices.iter().cycle().skip(1)) {
        let x = residual(a);
        let y = residual(b);
        if x.is_zero() || (!equality && x.is_negative()) {
            out.push(a.clone());
        }
        if (x.is_positive() && y.is_negative()) || (x.is_negative() && y.is_positive()) {
            out.push(mix(a, b, &(&x / (&x - &y))));
        }
    }
    out.dedup();
    if out.len() > 1 && out.last() == out.first() {
        out.pop();
    }
    out
}

fn intersect_charts(
    a: &ExactAffineChart,
    b: &ExactAffineChart,
    budget: usize,
    work: &mut usize,
) -> Option<Vec<Pair>> {
    let [[u0, u1], [v0, v1]] = a.domain();
    let mut vertices = [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]
        .map(|(u, v)| {
            let uv = [u.clone(), v.clone()];
            let st = b.project(&a.lift(&uv));
            [uv, st]
        })
        .to_vec();
    *work = 1;
    vertices = clip(&vertices, |p| b.height(&a.lift(&p[0])), true);
    for k in 0..2 {
        for bound in 0..2 {
            if vertices.is_empty() {
                return Some(vertices);
            }
            if *work >= budget {
                return None;
            }
            *work += 1;
            let limit = &b.domain()[k][bound];
            vertices = clip(
                &vertices,
                |p| {
                    if bound == 0 {
                        limit - &p[1][k]
                    } else {
                        &p[1][k] - limit
                    }
                },
                false,
            );
        }
    }
    Some(vertices)
}

fn narrow(uv: &[Q; 2]) -> Option<[f64; 2]> {
    Some([uv[0].to_f64()?, uv[1].to_f64()?])
}

fn distance(a: &SurfacePoint, b: &SurfacePoint) -> f64 {
    let [x, y, z] = sub(a.point, b.point);
    x.hypot(y).hypot(z)
}

fn point(surface: &Surface, plane: Plane, uv: [f64; 2]) -> Option<SurfacePoint> {
    let p = surface.evaluate(uv[0], uv[1]).ok()?.point;
    Some(SurfacePoint {
        uv,
        point: p,
        plane_residual: plane.distance(p).abs(),
    })
}

fn publish(
    surfaces: [&Surface; 2],
    planes: [Plane; 2],
    vertices: &[Pair],
    tolerance: f64,
) -> Option<Output> {
    let mut samples = Vec::new();
    let mut residual = 0f64;
    for vertex in vertices {
        let a = point(surfaces[0], planes[1], narrow(&vertex[0])?)?;
        let b = point(surfaces[1], planes[0], narrow(&vertex[1])?)?;
        let d = distance(&a, &b);
        if [d, a.plane_residual, b.plane_residual]
            .iter()
            .any(|r| !r.is_finite() || *r > tolerance)
        {
            return None;
        }
        // Distinct rational vertices that collapse on output cannot be used
        // as evidence for a lower-dimensional contact.
        if samples.iter().any(|(p, q): &(SurfacePoint, SurfacePoint)| {
            p.uv == a.uv || q.uv == b.uv || p.point == a.point || q.point == b.point
        }) {
            return None;
        }
        residual = residual.max(d).max(a.plane_residual).max(b.plane_residual);
        samples.push((a, b));
    }
    match samples.as_slice() {
        [] => None,
        [(a, b)] => Some(Output::Point {
            first: a.clone(),
            second: b.clone(),
            residual: distance(a, b),
        }),
        [(a, b), (c, d)] => {
            let line = |i: usize, start, end| {
                Box::new(SurfaceTrace::Line {
                    surface: surfaces[i].clone(),
                    plane: planes[1 - i],
                    start,
                    end,
                })
            };
            let first = line(0, a.uv, c.uv);
            let second = line(1, b.uv, d.uv);
            for i in 1..8 {
                let t = f64::from(i) / 8.;
                let p = first.evaluate(t).ok()?;
                let q = second.evaluate(t).ok()?;
                residual = residual
                    .max(distance(&p, &q))
                    .max(p.plane_residual)
                    .max(q.plane_residual);
            }
            (residual <= tolerance).then_some(Output::Curve {
                first,
                second,
                max_sample_residual: residual,
            })
        }
        _ => Some(Output::Overlap {
            first_boundary: samples.iter().map(|(p, _)| p.uv).collect(),
            second_boundary: samples.iter().map(|(_, p)| p.uv).collect(),
            points: samples.iter().map(|(p, _)| p.point).collect(),
            max_sample_residual: residual,
        }),
    }
}

pub(super) fn intersect(
    first: &Surface,
    second: &Surface,
    charts: [&ExactAffineChart; 2],
    options: Options,
) -> Report<Output> {
    let mut result = Report::default();
    let domain = [surface_domain(first), surface_domain(second)].concat();
    let Some(points) = intersect_charts(
        charts[0],
        charts[1],
        options.max_boxes,
        &mut result.boxes_visited,
    ) else {
        result.unresolved(domain, UnresolvedReason::BudgetExceeded);
        return result;
    };
    if !points.is_empty() {
        let output = plane(charts[0]).zip(plane(charts[1])).and_then(|(a, b)| {
            publish([first, second], [a, b], &points, options.distance_tolerance)
        });
        let Some(output) = output else {
            result.unresolved(domain, UnresolvedReason::NearCoincidence);
            return result;
        };
        result.components.push(output);
    }
    result.coverage = Coverage::Complete;
    result
}
