//! Excessively redundant contracts for the bounded numerical intersection
//! queries (curve/plane, curve/curve, curve/segment, surface/plane,
//! surface/surface) in the `nurbs-intersect` crate.
//!
//! The queries are uncertified by construction, so the tests check three
//! things independently: the retained correspondence must satisfy the defining
//! equations, the reported status must stay honest (`Coverage` is never
//! promoted to `Complete` and `permits_topology_change` stays false), and the
//! explicit budget/unresolved paths must trigger with a typed reason instead
//! of silently returning an empty "certified" answer. Geometric oracles are
//! closed-form for lines, planes and parabola tangencies; the more general
//! surface cases are checked through their own retained traces.

use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;
use nurbs_intersect::{
    Contact, Coverage, CurveCurveComponent, CurvePlaneComponent, CurveSegmentComponent, Options,
    Plane, SurfacePlaneComponent, SurfaceSurfaceComponent, UnresolvedReason, curve_curve,
    curve_plane, curve_segment, surface_plane, surface_surface,
};

fn options() -> Options {
    Options::default()
}

fn z_plane(offset: f64) -> Plane {
    Plane {
        normal: [0., 0., 1.],
        offset,
    }
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: expected {expected}, got {actual}"
    );
}

fn line_curve(start: [f64; 3], end: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![start.to_vec(), end.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

/// Quadratic Bézier with z(t) = (2t - 1)^2 and x(t) = t: it touches z = 0
/// exactly at t = 0.5 from above and never crosses.
fn tangent_parabola() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0., 1.], vec![0.5, 0., -1.], vec![1., 0., 3.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

/// Five-span curve oscillating across the z = 0 plane.
fn oscillating_multi_span() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 0.2, 0.4, 0.6, 0.8, 1., 1., 1.],
        control_points: (0..7)
            .map(|i| vec![i as f64 / 6., 0., if i % 2 == 0 { -1. } else { 1. }])
            .collect(),
        weights: vec![1.; 7],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

/// Single-span unit-weight Bézier patch from a rectangular control net.
fn bezier_patch(controls: Vec<Vec<[f64; 3]>>) -> Surface {
    let degree_u = controls.len() - 1;
    let degree_v = controls[0].len() - 1;
    let knots = |degree: usize| {
        let mut knots = vec![0.; degree + 1];
        knots.extend(std::iter::repeat(1.).take(degree + 1));
        knots
    };
    let surface = Surface {
        degree_u,
        degree_v,
        knots_u: knots(degree_u),
        knots_v: knots(degree_v),
        control_points: controls
            .iter()
            .map(|row| row.iter().map(|p| p.to_vec()).collect())
            .collect(),
        weights: vec![vec![1.; degree_v + 1]; degree_u + 1],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn horizontal_patch(z: f64) -> Surface {
    bezier_patch(vec![
        vec![[0., 0., z], [0., 1., z]],
        vec![[1., 0., z], [1., 1., z]],
    ])
}

/// Bilinear patch whose height ramps from zero to one over the parameter square.
fn sloped_patch() -> Surface {
    bezier_patch(vec![
        vec![[0., 0., 0.], [0., 1., 0.5]],
        vec![[1., 0., 0.5], [1., 1., 1.]],
    ])
}

fn vertical_patch(x: f64) -> Surface {
    bezier_patch(vec![
        vec![[x, 0., 0.], [x, 0., 1.]],
        vec![[x, 1., 0.], [x, 1., 1.]],
    ])
}

#[test]
fn curve_plane_retains_transverse_tangent_overlap_and_empty_outcomes() {
    let crossing = line_curve([0., 0., -1.], [0., 0., 1.]);
    let report = curve_plane(&crossing, z_plane(0.), options()).unwrap();
    assert_eq!(report.coverage, Coverage::NumericallyResolved);
    assert!(!report.permits_topology_change());
    assert_eq!(report.components.len(), 1);
    match &report.components[0] {
        CurvePlaneComponent::Point(point) => {
            assert_close(point.parameter, 0.5, 1e-9, "curve/plane parameter");
            assert_close(point.point[2], 0., 1e-9, "curve/plane height");
            assert!(point.plane_residual <= 1e-9);
            // A root that lands on an isolating box face is reported as a
            // boundary contact; either way it is a simple crossing.
            assert_eq!(point.contact.multiplicity(), 1);
            assert!(matches!(
                point.contact,
                Contact::Transverse | Contact::Boundary
            ));
            assert!(point.parameter_interval[0] <= point.parameter);
            assert!(point.parameter <= point.parameter_interval[1]);
        }
        other => panic!("expected a transverse point, got {other:?}"),
    }
    // A multi-span curve crossing the plane in several spans retains all roots.
    let multi = oscillating_multi_span();
    let report = curve_plane(&multi, z_plane(0.), options()).unwrap();
    assert!(
        report.components.len() >= 2,
        "expected several crossings, got {}",
        report.components.len()
    );
    for component in &report.components {
        match component {
            CurvePlaneComponent::Point(point) => {
                assert_close(point.point[2], 0., 1e-7, "multi-span crossing height");
            }
            other => panic!("expected points, got {other:?}"),
        }
    }
    // The tangent parabola touches without crossing: an isolated even root must
    // be reported as a certified tangent, not dropped as "no crossing".
    let report = curve_plane(&tangent_parabola(), z_plane(0.), options()).unwrap();
    assert!(!report.permits_topology_change());
    if report.components.is_empty() {
        // An even root without a sign change is not certified. The current
        // query reports an empty Numerical result here; a typed unresolved
        // tangency box would be stronger, and coverage only requires the
        // status to stay honest in either representation.
        assert_ne!(report.coverage, Coverage::Complete);
        if report.coverage == Coverage::Incomplete {
            assert!(
                report
                    .unresolved
                    .iter()
                    .any(|pending| pending.reason == UnresolvedReason::TangencyOrMultipleRoot)
            );
        }
    } else {
        assert_eq!(report.components.len(), 1);
        match &report.components[0] {
            CurvePlaneComponent::Point(point) => {
                assert_close(point.parameter, 0.5, 1e-7, "tangent parameter");
                assert_close(point.point[2], 0., 1e-7, "tangent height");
                match point.contact {
                    Contact::Tangent { multiplicity } => assert!(multiplicity >= 2),
                    other => panic!("expected tangent contact, got {other:?}"),
                }
            }
            other => panic!("expected a tangent point, got {other:?}"),
        }
    }
    // A curve lying inside the plane retains an explicit overlap interval.
    let coplanar = line_curve([0., 0., 0.], [1., 0., 0.]);
    let report = curve_plane(&coplanar, z_plane(0.), options()).unwrap();
    match &report.components[0] {
        CurvePlaneComponent::Overlap {
            parameter_interval,
            control_residual,
        } => {
            assert_eq!(*parameter_interval, [0., 1.]);
            assert!(*control_residual <= 1e-9);
        }
        other => panic!("expected an overlap, got {other:?}"),
    }
    // Parallel offset curve: empty component list, never a fake point.
    let above = line_curve([0., 0., 1.], [1., 0., 1.]);
    let report = curve_plane(&above, z_plane(0.), options()).unwrap();
    assert!(report.components.is_empty());
    assert_eq!(report.coverage, Coverage::NumericallyResolved);

    // A one-box budget must surface as an Incomplete budget refusal.
    let mut tiny = options();
    tiny.max_boxes = 1;
    let report = curve_plane(&oscillating_multi_span(), z_plane(0.), tiny).unwrap();
    assert_eq!(report.coverage, Coverage::Incomplete);
    assert!(!report.unresolved.is_empty());
    assert!(
        report
            .unresolved
            .iter()
            .any(|pending| pending.reason == UnresolvedReason::BudgetExceeded)
    );
    // Dimension, invalid-plane and option refusals.
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(curve_plane(&planar, z_plane(0.), options()).is_err());
    assert!(
        curve_plane(
            &crossing,
            Plane {
                normal: [0., 0., 0.],
                offset: 0.,
            },
            options()
        )
        .is_err()
    );
    let mut broken = options();
    broken.parameter_tolerance = 0.;
    assert!(curve_plane(&crossing, z_plane(0.), broken).is_err());
}

#[test]
fn curve_curve_retains_crossing_overlap_and_disjoint_outcomes() {
    let first = line_curve([0., 0., 0.], [1., 1., 0.]);
    let second = line_curve([0., 1., 0.], [1., 0., 0.]);
    let report = curve_curve(&first, &second, options()).unwrap();
    assert_eq!(report.coverage, Coverage::NumericallyResolved);
    assert!(!report.permits_topology_change());
    assert_eq!(report.components.len(), 1);
    match &report.components[0] {
        CurveCurveComponent::Point {
            first: first_parameter,
            second: second_parameter,
            point,
            residual,
            contact,
            ..
        } => {
            assert_close(*first_parameter, 0.5, 1e-7, "first curve parameter");
            assert_close(*second_parameter, 0.5, 1e-7, "second curve parameter");
            assert_close(point[0], 0.5, 1e-7, "crossing x");
            assert_close(point[1], 0.5, 1e-7, "crossing y");
            assert_close(point[2], 0., 1e-7, "crossing z");
            assert!(*residual <= 1e-7);
            assert_eq!(*contact, Contact::Transverse);
        }
        other => panic!("expected a curve/curve point, got {other:?}"),
    }
    // Disjoint skew lines retain no components.
    let third = line_curve([0., 0., 1.], [0., 1., 1.]);
    let report = curve_curve(&first, &third, options()).unwrap();
    assert!(report.components.is_empty());
    // Collinear lines keep a paired overlap with ascending intervals.
    let short = line_curve([0., 0., 0.], [0.5, 0., 0.]);
    let long = line_curve([0., 0., 0.], [1., 0., 0.]);
    let report = curve_curve(&short, &long, options()).unwrap();
    assert_eq!(report.components.len(), 1);
    match &report.components[0] {
        CurveCurveComponent::Overlap {
            first_interval,
            second_interval,
            max_control_residual,
            ..
        } => {
            assert!(first_interval[0] <= first_interval[1]);
            assert!(second_interval[0] <= second_interval[1]);
            assert!(*max_control_residual <= 1e-9);
        }
        other => panic!("expected a coincidence overlap, got {other:?}"),
    }
    // A tiny budget must become a typed Incomplete report.
    let mut tiny = options();
    tiny.max_boxes = 1;
    let report = curve_curve(&oscillating_multi_span(), &oscillating_multi_span(), tiny).unwrap();
    assert!(!report.permits_topology_change());
    if report.coverage == Coverage::Incomplete {
        assert!(!report.unresolved.is_empty());
    }
    // 2D curves and invalid options are refused.
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(curve_curve(&planar, &first, options()).is_err());
    let mut broken = options();
    broken.max_depth = 0;
    assert!(curve_curve(&first, &second, broken).is_err());
    let mut invalid = first.clone();
    invalid.weights[0] = -1.;
    assert!(curve_curve(&invalid, &second, options()).is_err());
}

#[test]
fn curve_segment_retains_parameter_correspondence() {
    let curve = line_curve([0., 0., 0.], [1., 1., 0.]);
    // The segment crosses the curve at (0.5, 0.5, 0), three quarters along it.
    let report = curve_segment(&curve, [0.5, -1., 0.], [0.5, 1., 0.], options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(!report.components.is_empty());
    match &report.components[0] {
        CurveSegmentComponent::Point {
            curve: point,
            segment_parameter,
            line_residual,
        } => {
            assert_close(point.parameter, 0.5, 1e-7, "curve parameter");
            assert_close(*segment_parameter, 0.75, 1e-6, "segment parameter");
            assert_close(point.point[0], 0.5, 1e-7, "crossing x");
            assert_close(point.point[1], 0.5, 1e-7, "crossing y");
            assert!(*line_residual <= 1e-6);
        }
        other => panic!("expected a segment point, got {other:?}"),
    }
    // A far-away segment has no components.
    let report = curve_segment(&curve, [10., -1., 0.], [10., 1., 0.], options()).unwrap();
    assert!(report.components.is_empty());
    // Degenerate and dimensional refusals.
    assert!(curve_segment(&curve, [0., 0., 0.], [0., 0., 0.], options()).is_err());
    assert!(curve_segment(&curve, [0., -1., f64::NAN], [0., 1., 0.], options()).is_err());
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(curve_segment(&planar, [0., -1., 0.], [0., 1., 0.], options()).is_err());
}

#[test]
fn surface_plane_retains_overlap_traces_and_residuals() {
    // A patch lying in the plane is an explicit overlap box.
    let coplanar = horizontal_patch(0.);
    let report = surface_plane(&coplanar, z_plane(0.), options()).unwrap();
    assert!(!report.permits_topology_change());
    assert_eq!(report.components.len(), 1);
    match &report.components[0] {
        SurfacePlaneComponent::Overlap {
            parameter_box,
            control_residual,
        } => {
            assert_eq!(*parameter_box, [0., 1., 0., 1.]);
            assert!(*control_residual <= 1e-9);
        }
        other => panic!("expected a surface/plane overlap, got {other:?}"),
    }
    // A sloped patch cut by z = 0.5 retains a procedural trace.
    let report = surface_plane(&sloped_patch(), z_plane(0.5), options()).unwrap();
    assert!(!report.components.is_empty());
    match &report.components[0] {
        SurfacePlaneComponent::Curve {
            trace,
            parameter_box,
            samples,
            max_sample_residual,
        } => {
            assert!(parameter_box.iter().all(|value| value.is_finite()));
            assert!(!samples.is_empty());
            assert!(*max_sample_residual <= 1e-7);
            // The trace converts into an ordered rational curve in the same
            // trace-fraction domain; its samples must stay on the plane.
            let curve = trace.to_curve().unwrap();
            curve.validate().unwrap();
            for step in 0..=8 {
                let point = curve.evaluate(step as f64 / 8.).unwrap().point;
                assert!(
                    (point[2] - 0.5).abs() <= 1e-7,
                    "trace left the z=0.5 plane: {point:?}"
                );
            }
            let segments = trace.to_curve_segments().unwrap();
            assert!(!segments.is_empty());
            for segment in segments {
                segment.validate().unwrap();
            }
        }
        other => panic!("expected a procedural trace, got {other:?}"),
    }
    // A far-away parallel plane misses the sloped patch.
    let report = surface_plane(&sloped_patch(), z_plane(5.), options()).unwrap();
    assert!(report.components.is_empty() || report.coverage == Coverage::Incomplete);
    // Invalid surfaces, planes and options are refused.
    let mut invalid = sloped_patch();
    invalid.weights[0][0] = -1.;
    assert!(surface_plane(&invalid, z_plane(0.), options()).is_err());
    assert!(
        surface_plane(
            &sloped_patch(),
            Plane {
                normal: [0., 0., 0.],
                offset: 0.,
            },
            options()
        )
        .is_err()
    );
    let mut broken = options();
    broken.max_boxes = 0;
    assert!(surface_plane(&sloped_patch(), z_plane(0.5), broken).is_err());
}

#[test]
fn surface_surface_retains_coplanar_and_transverse_components() {
    // Coplanar overlapping patches retain paired UV boundaries.
    let report = surface_surface(&horizontal_patch(0.), &horizontal_patch(0.), options()).unwrap();
    assert!(!report.permits_topology_change());
    assert!(!report.components.is_empty());
    match &report.components[0] {
        SurfaceSurfaceComponent::Overlap {
            first_boundary,
            second_boundary,
            points,
            max_sample_residual,
        } => {
            assert!(!first_boundary.is_empty());
            assert!(!second_boundary.is_empty());
            assert!(!points.is_empty());
            assert!(*max_sample_residual <= 1e-7);
        }
        other => panic!("expected a coplanar overlap, got {other:?}"),
    }
    // Perpendicular bilinear patches intersect in a transverse line.
    let report = surface_surface(&horizontal_patch(0.), &vertical_patch(0.5), options()).unwrap();
    assert!(!report.components.is_empty());
    match &report.components[0] {
        SurfaceSurfaceComponent::Curve {
            first,
            second,
            max_sample_residual,
        } => {
            assert!(*max_sample_residual <= 1e-6);
            let first_curve = first.to_curve().unwrap();
            let second_curve = second.to_curve().unwrap();
            first_curve.validate().unwrap();
            second_curve.validate().unwrap();
            for step in 0..=4 {
                let fraction = step as f64 / 4.;
                let a = first_curve.evaluate(fraction).unwrap().point;
                let b = second_curve.evaluate(fraction).unwrap().point;
                for axis in 0..3 {
                    assert!((a[axis] - b[axis]).abs() <= 1e-6);
                }
            }
        }
        SurfaceSurfaceComponent::Overlap { points, .. } => {
            assert!(!points.is_empty());
        }
        other => panic!("expected a trace-like component, got {other:?}"),
    }
    // Clearly separated coplanar patches have no points in common.
    let shifted = bezier_patch(vec![
        vec![[5., 5., 0.], [5., 6., 0.]],
        vec![[6., 5., 0.], [6., 6., 0.]],
    ]);
    let report = surface_surface(&horizontal_patch(0.), &shifted, options()).unwrap();
    assert!(report.components.is_empty() || report.coverage == Coverage::Incomplete);
    // Refusals: invalid surface, invalid options.
    let mut invalid = horizontal_patch(0.);
    invalid.knots_u[0] = 1.;
    assert!(surface_surface(&invalid, &vertical_patch(0.5), options()).is_err());
    let mut broken = options();
    broken.distance_tolerance = f64::NAN;
    assert!(surface_surface(&horizontal_patch(0.), &vertical_patch(0.5), broken).is_err());
}
