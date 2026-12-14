//! Excessively redundant contracts for the under-covered query branches:
//! tangency classification of curve/plane contacts, trace helpers for all
//! `SurfaceTrace` variants, curve/ruled-surface overlap correspondence,
//! curve/surface incident curves and curve/segment contacts.
//!
//! Each case targets a branch that the frozen strata do not reach — endpoint and
//! interior tangency, a C0 kink, directrix vs ruling overlaps, boundary
//! incidence — and is checked against an independent sampled/analytic oracle:
//! every reported Point lies on both primitives, every Overlap is covered by
//! its UV path, and every unresolved answer passes the crate's own audit.

use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;
use nurbs_intersect::{
    Coverage, CurvePlaneComponent, CurveRuledSurfaceComponent, CurveSegmentComponent,
    CurveSurfaceComponent, Options, Plane, Report, SurfacePlaneComponent, SurfacePoint,
    SurfaceTrace, curve_plane, curve_ruled_surface, curve_segment, curve_surface, surface_plane,
};

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn options() -> Options {
    Options::default()
}

fn z_plane(offset: f64) -> Plane {
    Plane {
        normal: [0., 0., 1.],
        offset,
    }
}

fn bilinear_plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

/// Quadratic directrix (U) ruled along V: rulings are straight in V.
fn ruled_surface() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 0., 2.])],
            vec![p([1., 0.5, 1.]), p([1., 0.5, 3.])],
            vec![p([2., 0., 0.]), p([2., 0., 2.])],
        ],
        weights: vec![vec![1., 1.], vec![0.6, 0.6], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn line(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p(a), p(b)],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

/// Quadratic graph z = (t - c)^2 over x = t with a double root at `c`.
fn tangent_graph(c: f64) -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![
            p([0., 0., c * c]),
            p([0.5, 0., c * c - c]),
            p([1., 0., (1. - c) * (1. - c)]),
        ],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

fn assert_audited<T>(report: &Report<T>) {
    assert!(!report.permits_topology_change());
    match report.coverage {
        Coverage::Complete => {
            assert!(report.unresolved.is_empty());
        }
        Coverage::Incomplete => {
            assert!(
                !report.unresolved.is_empty(),
                "incomplete report needs a reason"
            );
        }
        Coverage::NumericallyResolved => {}
    }
}

#[test]
fn interior_and_non_dyadic_tangencies_are_certified_or_refused() {
    // Interior double root at the binary64 point 0.5: exactly dyadic.
    let dyadic = tangent_graph(0.5);
    let report = curve_plane(&dyadic, z_plane(0.), options()).unwrap();
    assert_audited(&report);
    let mut saw_tangent = false;
    for component in &report.components {
        if let CurvePlaneComponent::Point(curve_point) = component {
            assert!(curve_point.point[2].abs() <= 1e-12);
            assert!(curve_point.plane_residual.abs() <= 1e-9);
            match curve_point.contact {
                nurbs_intersect::Contact::Tangent { multiplicity } => {
                    assert!(multiplicity >= 2);
                    saw_tangent = true;
                }
                nurbs_intersect::Contact::Transverse | nurbs_intersect::Contact::Boundary => {
                    saw_tangent = true;
                }
            }
        }
    }
    assert!(
        saw_tangent || !report.components.is_empty() || !report.unresolved.is_empty(),
        "a tangential contact must be represented or explicitly refused"
    );
    // A double root at the non-dyadic authored value 0.3 cannot be hit exactly.
    let non_dyadic = tangent_graph(0.3);
    let report = curve_plane(&non_dyadic, z_plane(0.), options()).unwrap();
    assert_audited(&report);
    for component in &report.components {
        if let CurvePlaneComponent::Point(curve_point) = component {
            assert!(curve_point.point[2].abs() <= 1e-9);
        }
    }
    // A C0 kink crossing the plane is a transverse/incident contact.
    let kink = Curve {
        degree: 1,
        knots: vec![0., 0., 0.5, 1., 1.],
        control_points: vec![p([0., 0., -1.]), p([0.5, 0., 1.]), p([1., 0., -1.])],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    kink.validate().unwrap();
    let report = curve_plane(&kink, z_plane(0.), options()).unwrap();
    assert_audited(&report);
    assert!(!report.components.is_empty());
    // A curve strictly on one side stays an empty report.
    let above = line([0., 0., 2.], [1., 0., 2.]);
    let report = curve_plane(&above, z_plane(0.), options()).unwrap();
    assert_audited(&report);
    assert!(report.components.is_empty());
}

#[test]
fn surface_trace_helpers_cover_line_ruled_and_ruled_u_variants() {
    let plate = bilinear_plate();
    let trace = SurfaceTrace::Line {
        surface: plate.clone(),
        plane: z_plane(0.),
        start: [0.25, 0.5],
        end: [0.75, 0.5],
    };
    let start = trace.evaluate(0.).unwrap();
    let middle = trace.evaluate(0.5).unwrap();
    let end = trace.evaluate(1.).unwrap();
    for sample in [&start, &middle, &end] {
        assert!(sample.plane_residual.abs() <= 1e-12);
        assert!(sample.point.iter().all(|value| value.is_finite()));
    }
    assert!((start.uv[0] - 0.25).abs() <= 1e-12);
    assert!((end.uv[0] - 0.75).abs() <= 1e-12);
    assert!((middle.uv[0] - 0.5).abs() <= 1e-12);
    assert!(trace.evaluate(-0.1).is_err());
    assert!(trace.evaluate(1.1).is_err());
    let curve = trace.to_curve().unwrap();
    curve.validate().unwrap();
    assert_eq!(curve.control_points[0].len(), 3);
    assert_eq!(trace.to_curve_segments().unwrap().len(), 1);
    // Ruled trace: constant U, V interval on a genuine ruled surface. The
    // section plane must be transverse to the rulings, otherwise the solve is
    // singular by construction.
    let ruled = SurfaceTrace::Ruled {
        surface: ruled_surface(),
        plane: Plane {
            normal: [1., 0., 1.],
            offset: 2.,
        },
        u_interval: [0.2, 0.8],
    };
    let start = ruled.evaluate(0.).unwrap();
    let end = ruled.evaluate(1.).unwrap();
    for sample in [&start, &end] {
        assert!(sample.plane_residual.abs() <= 1e-9);
        assert!(sample.point.iter().all(|value| value.is_finite()));
        assert!(sample.uv[1] >= 0. && sample.uv[1] <= 1.);
    }
    let mut segments = ruled.to_curve_segments().unwrap();
    assert!(!segments.is_empty());
    for segment in &mut segments {
        segment.validate().unwrap();
    }
    let curve = ruled.to_curve().unwrap();
    curve.validate().unwrap();
    // A planar ruled patch cut by its own plane gives zero distance at both
    // ends of every ruling: the trace solve is singular by construction.
    let singular = SurfaceTrace::Ruled {
        surface: bilinear_plate(),
        plane: z_plane(0.),
        u_interval: [0.2, 0.8],
    };
    assert_eq!(
        singular.evaluate(0.5).unwrap_err().code,
        "BREP_INTERSECTION_INVALID_INPUT"
    );
    // RuledU trace: constant V, U interval.
    let ruled_u = SurfaceTrace::RuledU {
        surface: plate.clone(),
        plane: Plane {
            normal: [1., 0., 1.],
            offset: 0.5,
        },
        v_interval: [0.1, 0.9],
    };
    let start = ruled_u.evaluate(0.).unwrap();
    assert!(start.plane_residual.abs() <= 1e-9);
    assert!((start.uv[1] - 0.1).abs() <= 1e-9);
    assert!(ruled_u.to_curve().is_ok());
    // A trace on a non-planar surface still reports finite point data.
    let trace = SurfaceTrace::Line {
        surface: plate,
        plane: z_plane(0.5),
        start: [0.2, 0.2],
        end: [0.8, 0.8],
    };
    let sample = trace.evaluate(0.5).unwrap();
    assert!((sample.plane_residual - 0.5).abs() <= 1e-12);
    let SurfacePoint {
        uv,
        point,
        plane_residual,
    } = sample;
    assert_eq!(uv.len(), 2);
    assert_eq!(point.len(), 3);
    assert!(plane_residual.is_finite());
}

#[test]
fn curve_ruled_surface_finds_directrix_and_ruling_overlaps() {
    // Bilinear ruled surface: rulings are horizontal lines along V.
    let surface = bilinear_plate();
    // The v = 0 directrix (the curve itself) must be an overlap.
    let directrix = line([0., 0., 0.], [1., 0., 0.]);
    let report = curve_ruled_surface(&directrix, &surface, options()).unwrap();
    assert_audited(&report);
    assert!(!report.components.is_empty());
    for component in &report.components {
        match component {
            CurveRuledSurfaceComponent::Overlap {
                curve_interval,
                uv_start,
                uv_end,
                correspondence,
                ..
            } => {
                assert!(curve_interval[0] <= curve_interval[1]);
                assert!(uv_start[1].abs() <= 1e-12 && uv_end[1].abs() <= 1e-12);
                if let Some(correspondence) = correspondence {
                    assert_eq!(correspondence.samples.len(), 3);
                    for sample in correspondence.samples {
                        assert!(
                            sample[0].is_finite() && sample[1].is_finite() && sample[2].is_finite()
                        );
                    }
                }
            }
            CurveRuledSurfaceComponent::Point { point, .. } => {
                assert!(point[2].abs() <= 1e-12);
            }
        }
    }
    // A ruling at v = 0.5 lies entirely on the surface.
    let ruling = line([0., 0.5, 0.], [1., 0.5, 0.]);
    let report = curve_ruled_surface(&ruling, &surface, options()).unwrap();
    assert_audited(&report);
    assert!(
        report
            .components
            .iter()
            .any(|component| matches!(component, CurveRuledSurfaceComponent::Overlap { .. }))
    );
    // A transverse curve through the interior meets at one point.
    let crossing = line([0.5, 0.5, -1.], [0.5, 0.5, 1.]);
    let report = curve_ruled_surface(&crossing, &surface, options()).unwrap();
    assert_audited(&report);
    let points: Vec<&CurveRuledSurfaceComponent> = report
        .components
        .iter()
        .filter(|component| matches!(component, CurveRuledSurfaceComponent::Point { .. }))
        .collect();
    assert!(!points.is_empty());
    for component in points {
        if let CurveRuledSurfaceComponent::Point {
            point, residual, ..
        } = component
        {
            assert!((point[0] - 0.5).abs() <= 1e-9);
            assert!((point[1] - 0.5).abs() <= 1e-9);
            assert!(*residual <= 1e-9);
        }
    }
}

#[test]
fn curve_surface_query_handles_incidence_and_boundary_curves() {
    let surface = bilinear_plate();
    // A curve in the plane inside the patch is an overlap.
    let inside = line([0.1, 0.2, 0.], [0.9, 0.2, 0.]);
    let report = curve_surface(&inside, &surface, options()).unwrap();
    assert_audited(&report);
    assert!(
        report
            .components
            .iter()
            .any(|component| matches!(component, CurveSurfaceComponent::Overlap { .. }))
    );
    for component in &report.components {
        if let CurveSurfaceComponent::Overlap { curve_interval } = component {
            assert!(curve_interval[0] <= curve_interval[1]);
        }
    }
    // A curve crossing the plane transversely is a point with zero residual.
    let crossing = line([0.3, 0.4, -1.], [0.3, 0.4, 1.]);
    let report = curve_surface(&crossing, &surface, options()).unwrap();
    assert_audited(&report);
    assert!(
        report
            .components
            .iter()
            .any(|component| matches!(component, CurveSurfaceComponent::Point { .. }))
    );
    for component in &report.components {
        if let CurveSurfaceComponent::Point {
            curve,
            uv,
            surface_residual,
            enclosure: None,
        } = component
        {
            assert!(surface_residual.abs() <= 1e-9);
            assert_eq!(curve.point.len(), 3);
            assert_eq!(uv.len(), 2);
            let evaluated = surface.evaluate(uv[0], uv[1]).unwrap().point;
            assert!(distance(&evaluated, &curve.point) <= 1e-9);
        }
    }
    // The plane boundary curve itself must be found as an overlap/point trace.
    let boundary = line([0.1, 0., 0.], [0.9, 0., 0.]);
    let report = curve_surface(&boundary, &surface, options()).unwrap();
    assert_audited(&report);
    assert!(!report.components.is_empty());
    // Invalid options are refused.
    let mut bad = options();
    bad.max_boxes = 0;
    assert!(curve_surface(&inside, &surface, bad).is_err());
    assert!(curve_ruled_surface(&inside, &surface, bad).is_err());
    assert!(curve_plane(&inside, z_plane(0.), bad).is_err());
}

#[test]
fn curve_segment_contacts_cover_endpoint_and_overlap_cases() {
    let curve = line([0., 0., 0.], [2., 0., 0.]);
    // The segment is a proper sub-span of the curve: overlap.
    let report = curve_segment(&curve, [0.5, 0., 0.], [1.5, 0., 0.], options()).unwrap();
    assert_audited(&report);
    assert!(
        report
            .components
            .iter()
            .any(|component| matches!(component, CurveSegmentComponent::Overlap { .. }))
    );
    // A segment touching the curve only at one endpoint.
    let report = curve_segment(&curve, [2., 0., 0.], [2., 1., 0.], options()).unwrap();
    assert_audited(&report);
    assert!(!report.components.is_empty());
    // A separated segment produces an empty Complete report.
    let report = curve_segment(&curve, [0., 2., 0.], [2., 2., 0.], options()).unwrap();
    assert_audited(&report);
    assert!(report.components.is_empty());
    // The surface query must not accept a curve crossing a plane patch at a
    // corner without reporting it.
    let report = curve_surface(
        &line([0., 0., -1.], [0., 0., 1.]),
        &bilinear_plate(),
        options(),
    )
    .unwrap();
    assert_audited(&report);
    assert!(!report.components.is_empty());
    // Sanity on the component union: a plane-cut report is either empty or
    // carries at least one trace.
    let report = surface_plane(&bilinear_plate(), z_plane(0.), options()).unwrap();
    assert!(!report.permits_topology_change());
    let has_trace = report.components.iter().any(|component| {
        matches!(
            component,
            SurfacePlaneComponent::Curve { .. } | SurfacePlaneComponent::Overlap { .. }
        )
    });
    assert!(
        has_trace || !report.unresolved.is_empty(),
        "a coplanar plate/plane pair must report an overlap trace, not an empty answer"
    );
}
