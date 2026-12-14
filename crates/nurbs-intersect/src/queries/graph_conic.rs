//! Reuse the original graph census for a common XY projection and for
//! homogeneous plane equations that are exactly representable as a graph.
//! Published paths still go through the numerical query contract.
use super::*;
use num_rational::BigRational as Q;
use num_traits::ToPrimitive;
use nurbs_core::ss_intersection::{self as ss, QuadraticGraphSSKind as Kind};

const OPERATIONS_PER_CELL: usize = 128;

struct Section {
    edges: Vec<(ss::GraphEdgeCurves, u32)>,
    points: Vec<ss::GraphCurveVertex>,
    cells: usize,
}

fn reduce(a: &Surface, b: &Surface, opts: Options) -> Option<Section> {
    let size = |s: &Surface| s.weights.len() * s.weights[0].len();
    let minimum = size(a) + size(b);
    if minimum > opts.max_boxes.min(4096) {
        return None;
    }
    let sources = ss::FiberSources::new(a, b).ok()?;
    let work = (opts.max_boxes - minimum) * OPERATIONS_PER_CELL;
    let Ok(original) = ss::qualify_quadratic_graph_ss(
        &sources,
        ss::QuadraticGraphSSLimits {
            max_operations: work.min(4096),
        },
    ) else {
        let open = ss::qualify_open_graph_conic(
            a,
            b,
            ss::GraphCurveTolerances {
                world: opts.distance_tolerance * 0.25,
                uv: opts.parameter_tolerance,
            },
            ss::QuadraticGraphSSLimits {
                max_operations: work.min(4096),
            },
            ss::GraphCurveBuildLimits {
                max_operations: work.min(1_000_000),
            },
        )
        .ok()?;
        let cells =
            minimum + (open.classification_work + open.curve_work).div_ceil(OPERATIONS_PER_CELL);
        return (cells <= opts.max_boxes).then(|| Section {
            points: vec![],
            edges: open.edges.into_iter().map(|e| (e, 1)).collect(),
            cells,
        });
    };
    if !original.covers_entire_surfaces() || original.kind() == Kind::CoincidentPatch {
        return None;
    }
    let budget = work.checked_sub(original.operations())?.min(1_000_000);
    if budget == 0 {
        return None;
    }
    let curves = original
        .construct_graph_curves_with_dyadic_proposals(
            ss::GraphCurveTolerances {
                world: opts.distance_tolerance * 0.25,
                uv: opts.parameter_tolerance,
            },
            ss::GraphCurveBuildLimits {
                max_operations: budget,
            },
        )
        .ok()?;
    let cells =
        minimum + (original.operations() + curves.operations()).div_ceil(OPERATIONS_PER_CELL);
    (cells <= opts.max_boxes).then(|| Section {
        points: isolated(&curves).cloned().collect(),
        edges: curves
            .edges()
            .iter()
            .map(|e| {
                (
                    e.clone(),
                    curves.original().edges()[e.original_edge].multiplicity as u32,
                )
            })
            .collect(),
        cells,
    })
}

fn isolated(c: &ss::QualifiedGraphCurves) -> impl Iterator<Item = &ss::GraphCurveVertex> {
    c.vertices().iter().filter(|v| {
        !c.original()
            .edges()
            .iter()
            .any(|e| e.vertices.contains(&v.original_vertex))
    })
}

fn trace(
    surface: &Surface,
    plane: Option<Plane>,
    multiplicity: u32,
    e: &ss::GraphEdgeCurves,
    side: usize,
) -> SurfaceTrace {
    SurfaceTrace::Pcurve {
        surface: surface.clone(),
        plane,
        uv_curve: e.pcurves[side].clone(),
        multiplicity: Some(multiplicity),
    }
}

fn point(s: &Surface, uv: [f64; 2], plane: Option<Plane>) -> Option<SurfacePoint> {
    let point = s.evaluate_validated(uv[0], uv[1]).ok()?.point;
    Some(SurfacePoint {
        uv,
        point,
        plane_residual: plane.map_or(0., |p| p.distance(point).abs()),
    })
}

pub(super) fn pair(
    a: &Surface,
    b: &Surface,
    opts: Options,
) -> Option<Report<SurfaceSurfaceComponent>> {
    let Section {
        edges,
        points,
        cells,
    } = reduce(a, b, opts)?;
    let mut out = Report {
        boxes_visited: cells,
        ..Report::default()
    };
    for v in &points {
        let first = point(a, v.native_uv[0], None)?;
        let second = point(b, v.native_uv[1], None)?;
        let residual = distance(first.point, second.point);
        if !residual.is_finite() || residual > opts.distance_tolerance {
            return None;
        }
        out.components.push(SurfaceSurfaceComponent::Point {
            first,
            second,
            residual,
        });
    }
    for (e, multiplicity) in &edges {
        let first = trace(a, None, *multiplicity, e, 0);
        let second = trace(b, None, *multiplicity, e, 1);
        let mut maximum = 0_f64;
        for i in 0..=8 {
            let t = f64::from(i) / 8.;
            let d = distance(
                first.evaluate(t).ok()?.point,
                second.evaluate(t).ok()?.point,
            );
            if !d.is_finite() || d > opts.distance_tolerance {
                return None;
            }
            maximum = maximum.max(d);
        }
        out.components.push(SurfaceSurfaceComponent::Curve {
            first: Box::new(first),
            second: Box::new(second),
            max_sample_residual: maximum,
        });
    }
    Some(out)
}

/// The denominator is positive. Lift the exact scalar numerator to an
/// auxiliary graph on the normalized parameter square. Never round a pole
/// to force the graph reduction to succeed.
fn residual(s: &Surface, p: Plane) -> Option<Surface> {
    if s.periodic_u
        || s.periodic_v
        || s.degree_u > 2
        || s.degree_v > 2
        || s.weights.len() != s.degree_u + 1
        || s.weights[0].len() != s.degree_v + 1
    {
        return None;
    }
    let q = Q::from_float;
    let mut field = s.clone();
    for (i, row) in field.control_points.iter_mut().enumerate() {
        for (j, point) in row.iter_mut().enumerate() {
            let mut z = -q(p.offset)?;
            for (&a, &b) in point.iter().zip(&p.normal) {
                z += q(a)? * q(b)?;
            }
            z *= q(s.weights[i][j])?;
            let f = z.to_f64()?;
            if q(f)? != z {
                return None;
            }
            *point = vec![
                i as f64 / s.degree_u as f64,
                j as f64 / s.degree_v as f64,
                f,
            ];
            field.weights[i][j] = 1.;
        }
    }
    Some(field)
}

pub(super) fn section(
    s: &Surface,
    p: Plane,
    opts: Options,
) -> Option<Report<SurfacePlaneComponent>> {
    if opts.max_boxes < 8 {
        return None;
    }
    let field = residual(s, p)?;
    let zero = nurbs_core::patches::plane([0.; 3], [1., 0., 0.], [0., 1., 0.]).ok()?;
    let Section {
        edges,
        points,
        cells,
    } = reduce(&field, &zero, opts)?;
    let plane = p.normalized().ok()?;
    let mut out = Report {
        boxes_visited: cells,
        ..Report::default()
    };
    for v in &points {
        let pt = point(s, v.native_uv[0], Some(plane))?;
        if !pt.plane_residual.is_finite() || pt.plane_residual > opts.distance_tolerance {
            return None;
        }
        out.components.push(SurfacePlaneComponent::Point(pt));
    }
    for (e, multiplicity) in &edges {
        let path = trace(s, Some(plane), *multiplicity, e, 0);
        add_trace(&mut out, surface_domain(s), path, opts.distance_tolerance).ok()?;
    }
    Some(out)
}
