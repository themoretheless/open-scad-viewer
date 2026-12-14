//! Excessively redundant contracts for the analytic intersection stratum and
//! its independent coverage/evidence audits.
//!
//! Every analytic pair is checked against the closed-form quadric geometry it
//! claims to solve: plane/sphere sections against the exact circle/sphere
//! equation, parallel cylinders against the two-generator construction,
//! sphere pairs against the radical-plane circle, coaxal tori against the
//! bounding-sphere separation rule. Empty and tangent outcomes are checked as
//! strictly as non-empty ones, and every `Complete` publication is re-audited
//! by `coverage_verifier`, which must reject incomplete or unstratified
//! reports even when the component list happens to look plausible.
//!
//! Refusal paths are exercised with zero/negative radii, degenerate axes,
//! unsupported pairs and over-budget options; the narrow G6 positive-cell
//! predicates are checked on both admitted and out-of-matrix surfaces.

use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;
use nurbs_intersect::analytic_ss::{
    AnalyticSsComponent, FiniteCone, FiniteCylinder, complete_line_plane, cone_cone,
    cylinder_cylinder, cylinder_sphere, plane_cone, plane_cylinder, plane_sphere, plane_torus,
    sphere_sphere, torus_torus,
};
use nurbs_intersect::coverage_verifier::{
    certify_lifted_uv_coverage, verify_complete_report, verify_complete_with_strata,
    verify_incomplete_refusal, verify_uv_arrangement_coverage,
};
use nurbs_intersect::nurbs_ss::{
    G6Component, IsoEndpointLocation, affine_graph_projection, affine_plane_uv, bbox,
    complete_empty, complete_line, is_bezier_le3_positive, is_uniform_bicubic_positive,
    planar_support, positive_multispan_graph, rational_weight_bounds,
    rational_weights_constant_on_fixed_axis, uv_location,
};
use nurbs_intersect::{
    Contact, Coverage, CurvePlaneComponent, Options, Plane, Report, UnresolvedReason,
};

fn default_options() -> Options {
    Options::default()
}

fn z_plane(offset: f64) -> Plane {
    Plane {
        normal: [0., 0., 1.],
        offset,
    }
}

fn x_plane(offset: f64) -> Plane {
    Plane {
        normal: [1., 0., 0.],
        offset,
    }
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: expected {expected}, got {actual}"
    );
}

fn assert_point(actual: [f64; 3], expected: [f64; 3], tolerance: f64) {
    for axis in 0..3 {
        assert_close(
            actual[axis],
            expected[axis],
            tolerance,
            "component point axis",
        );
    }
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

/// Horizontal bilinear patch spanning [0, 1] x [0, 1] in X/Y at height `z`.
fn plane_patch(z: f64) -> Surface {
    bezier_patch(vec![
        vec![[0., 0., z], [0., 1., z]],
        vec![[1., 0., z], [1., 1., z]],
    ])
}

/// Uniform bicubic patch (single span, unit weights) with a genuinely curved
/// graph: z = x^2 - y^2 over [0, 1]^2.
fn cubic_graph_patch() -> Surface {
    let values = |i: usize, j: usize| {
        let x = i as f64 / 3.;
        let y = j as f64 / 3.;
        [x, y, x * x - y * y]
    };
    bezier_patch(
        (0..4)
            .map(|i| (0..4).map(|j| values(i, j)).collect())
            .collect(),
    )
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

#[test]
fn report_invariants_keep_topology_authority_off_and_record_refusals() {
    let mut report: Report<AnalyticSsComponent> = Report::default();
    assert_eq!(report.coverage, Coverage::NumericallyResolved);
    assert!(!report.permits_topology_change());
    assert!(report.components.is_empty());
    assert!(report.unresolved.is_empty());
    report.unresolved(vec![0., 1.], UnresolvedReason::BudgetExceeded);
    assert_eq!(report.coverage, Coverage::Incomplete);
    assert_eq!(report.unresolved.len(), 1);
    assert_eq!(report.unresolved[0].parameter_box, vec![0., 1.]);
    assert_eq!(
        report.unresolved[0].reason,
        UnresolvedReason::BudgetExceeded
    );
    assert!(!report.permits_topology_change());
    // The analytic Complete builder is a distinct, explicit constructor.
    let complete = complete_empty();
    assert_eq!(complete.coverage, Coverage::Complete);
    assert!(complete.unresolved.is_empty());
    let line = complete_line([0., 0., 0.], [1., 1., 1.]);
    assert_eq!(line.coverage, Coverage::Complete);
    assert!(matches!(line.components[0], G6Component::Line { .. }));
}

#[test]
fn line_plane_analytic_cases_cover_crossing_overlap_boundary_and_miss() {
    // Transverse crossing at the midpoint.
    let report =
        complete_line_plane([0., 0., -1.], [0., 0., 1.], z_plane(0.), default_options()).unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    assert_eq!(report.components.len(), 1);
    match &report.components[0] {
        CurvePlaneComponent::Point(point) => {
            assert_close(point.parameter, 0.5, 1e-15, "line/plane parameter");
            assert_point(point.point, [0., 0., 0.], 1e-15);
            assert_close(point.plane_residual, 0., 1e-15, "line/plane residual");
            assert_eq!(point.contact, Contact::Transverse);
            assert_eq!(point.parameter_interval, [0.5, 0.5]);
        }
        other => panic!("expected a transverse point, got {other:?}"),
    }
    // A non-normalized plane scales to the same geometric answer.
    let scaled = complete_line_plane(
        [0., 0., -1.],
        [0., 0., 3.],
        Plane {
            normal: [0., 0., 2.],
            offset: 0.,
        },
        default_options(),
    )
    .unwrap();
    match &scaled.components[0] {
        CurvePlaneComponent::Point(point) => {
            assert_close(point.parameter, 0.25, 1e-15, "scaled plane parameter");
        }
        other => panic!("expected a transverse point, got {other:?}"),
    }
    // A segment entirely inside the plane is an overlap.
    let overlap =
        complete_line_plane([0., 0., 0.], [1., 0., 0.], z_plane(0.), default_options()).unwrap();
    match &overlap.components[0] {
        CurvePlaneComponent::Overlap {
            parameter_interval,
            control_residual,
        } => {
            assert_eq!(*parameter_interval, [0., 1.]);
            assert_close(*control_residual, 0., 1e-15, "overlap residual");
        }
        other => panic!("expected an overlap, got {other:?}"),
    }
    // An end point on the plane is a boundary contact with the end parameter.
    for (start, end, expected_parameter) in [
        ([0., 0., 0.], [0., 0., 1.], 0.),
        ([0., 0., 1.], [0., 0., 0.], 1.),
    ] {
        let report = complete_line_plane(start, end, z_plane(0.), default_options()).unwrap();
        match &report.components[0] {
            CurvePlaneComponent::Point(point) => {
                assert_eq!(point.contact, Contact::Boundary);
                assert_close(
                    point.parameter,
                    expected_parameter,
                    1e-15,
                    "boundary parameter",
                );
            }
            other => panic!("expected a boundary point, got {other:?}"),
        }
    }
    // Parallel offset segment misses the plane.
    let miss =
        complete_line_plane([0., 0., 1.], [1., 0., 1.], z_plane(0.), default_options()).unwrap();
    assert_eq!(miss.coverage, Coverage::Complete);
    assert!(miss.components.is_empty());
    // Invalid inputs are typed refusals.
    assert!(
        complete_line_plane(
            [0., 0., 0.],
            [1., 0., 0.],
            Plane {
                normal: [0., 0., 0.],
                offset: 0.,
            },
            default_options()
        )
        .is_err()
    );
    assert!(
        complete_line_plane(
            [f64::NAN, 0., 0.],
            [1., 0., 0.],
            z_plane(0.),
            default_options()
        )
        .is_err()
    );
    assert!(
        complete_line_plane(
            [0., 0., 0.],
            [1., 0., 0.],
            Plane {
                normal: [0., 0., 1.],
                offset: f64::NAN,
            },
            default_options()
        )
        .is_err()
    );
    let mut bad_options = default_options();
    bad_options.distance_tolerance = 0.;
    assert!(complete_line_plane([0., 0., -1.], [0., 0., 1.], z_plane(0.), bad_options).is_err());
    let mut bad_options = default_options();
    bad_options.max_boxes = 0;
    assert!(complete_line_plane([0., 0., -1.], [0., 0., 1.], z_plane(0.), bad_options).is_err());
}

#[test]
fn plane_sphere_sections_match_the_quadric_oracle() {
    for (offset, expected_radius) in [(0., 2.), (1., 3f64.sqrt()), (-1., 3f64.sqrt())] {
        let report = plane_sphere(z_plane(offset), [0., 0., 0.], 2., default_options()).unwrap();
        assert_eq!(report.coverage, Coverage::Complete);
        match &report.components[0] {
            AnalyticSsComponent::Circle {
                center,
                normal,
                radius,
            } => {
                assert_point(*center, [0., 0., offset], 1e-15);
                assert_close(normal[2].abs(), 1., 1e-15, "section normal");
                assert_close(*radius, expected_radius, 1e-14, "section radius");
            }
            other => panic!("expected a circle, got {other:?}"),
        }
    }
    // Tangency at either pole is a certified multiplicity-two point.
    for offset in [2., -2.] {
        let report = plane_sphere(z_plane(offset), [0., 0., 0.], 2., default_options()).unwrap();
        assert_eq!(report.coverage, Coverage::Complete);
        match &report.components[0] {
            AnalyticSsComponent::Point { point, contact } => {
                assert_point(*point, [0., 0., offset], 1e-15);
                assert_eq!(*contact, Contact::Tangent { multiplicity: 2 });
            }
            other => panic!("expected a tangent point, got {other:?}"),
        }
    }
    // Miss outside the sphere, and an off-center sphere shifts the section.
    for offset in [3., -3.] {
        let report = plane_sphere(z_plane(offset), [0., 0., 0.], 2., default_options()).unwrap();
        assert_eq!(report.coverage, Coverage::Complete);
        assert!(matches!(report.components[0], AnalyticSsComponent::Empty));
    }
    let report = plane_sphere(z_plane(0.), [5., -2., 0.], 2., default_options()).unwrap();
    match &report.components[0] {
        AnalyticSsComponent::Circle { center, radius, .. } => {
            assert_point(*center, [5., -2., 0.], 1e-15);
            assert_close(*radius, 2., 1e-15, "off-center radius");
        }
        other => panic!("expected an off-center circle, got {other:?}"),
    }
    for radius in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(plane_sphere(z_plane(0.), [0., 0., 0.], radius, default_options()).is_err());
    }
    assert!(plane_sphere(z_plane(0.), [f64::NAN, 0., 0.], 1., default_options()).is_err());
}

#[test]
fn plane_cylinder_sections_cover_circle_generators_tangency_and_miss() {
    let cylinder = |plane: Plane| {
        plane_cylinder(
            plane,
            [0., 0., 0.],
            [0., 0., 1.],
            1.,
            [-1., 1.],
            default_options(),
        )
    };
    // Perpendicular cut: a circle at the requested height.
    let report = cylinder(z_plane(0.5)).unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    match &report.components[0] {
        AnalyticSsComponent::Circle {
            center,
            normal,
            radius,
        } => {
            assert_point(*center, [0., 0., 0.5], 1e-15);
            assert_close(normal[2].abs(), 1., 1e-15, "cylinder section normal");
            assert_close(*radius, 1., 1e-15, "cylinder section radius");
        }
        other => panic!("expected a circle, got {other:?}"),
    }
    // A sealed cut outside the finite height has no intersection.
    assert!(matches!(
        cylinder(z_plane(2.)).unwrap().components[0],
        AnalyticSsComponent::Empty
    ));
    // A plane through the axis produces two generators.
    let report = cylinder(x_plane(0.)).unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    assert_eq!(report.components.len(), 2);
    for component in &report.components {
        match component {
            AnalyticSsComponent::Line { start, end } => {
                let (low, high) = if start[2] <= end[2] {
                    (start, end)
                } else {
                    (end, start)
                };
                assert_close(low[2], -1., 1e-15, "generator start height");
                assert_close(high[2], 1., 1e-15, "generator end height");
                assert_close(low[1].abs(), 1., 1e-14, "generator radial offset");
                assert_close(low[0], 0., 1e-15, "generator plane offset");
            }
            other => panic!("expected a generator line, got {other:?}"),
        }
    }
    // An offset parallel plane cuts a chord: |y| = sqrt(1 - x^2).
    let report = cylinder(x_plane(0.5)).unwrap();
    assert_eq!(report.components.len(), 2);
    for component in &report.components {
        match component {
            AnalyticSsComponent::Line { start, .. } => {
                assert_close(start[0], 0.5, 1e-15, "chord plane offset");
                assert_close(start[1].abs(), 0.75f64.sqrt(), 1e-14, "chord half width");
            }
            other => panic!("expected a chord generator, got {other:?}"),
        }
    }
    // A tangent plane touches along one generator with multiplicity two.
    let report = cylinder(x_plane(1.)).unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    match &report.components[0] {
        AnalyticSsComponent::TangentLine {
            start,
            end,
            multiplicity,
        } => {
            assert_eq!(*multiplicity, 2);
            assert_close(start[0], 1., 1e-15, "tangent line offset");
            assert_close(end[0], 1., 1e-15, "tangent line offset");
            assert_close(start[1], 0., 1e-14, "tangent line y");
            assert_close(end[1], 0., 1e-14, "tangent line y");
        }
        other => panic!("expected a tangent line, got {other:?}"),
    }
    assert!(matches!(
        cylinder(x_plane(1.5)).unwrap().components[0],
        AnalyticSsComponent::Empty
    ));
    // Parameter refusals.
    for radius in [0., -1., f64::NAN] {
        assert!(
            plane_cylinder(
                z_plane(0.),
                [0., 0., 0.],
                [0., 0., 1.],
                radius,
                [-1., 1.],
                default_options()
            )
            .is_err()
        );
    }
    assert!(
        plane_cylinder(
            z_plane(0.),
            [0., 0., 0.],
            [0., 0., 1.],
            1.,
            [1., -1.],
            default_options()
        )
        .is_err()
    );
    assert!(
        plane_cylinder(
            z_plane(0.),
            [0., 0., 0.],
            [0., 0., 0.],
            1.,
            [-1., 1.],
            default_options()
        )
        .is_err()
    );
}

#[test]
fn plane_cone_sections_match_the_similar_triangle_oracle() {
    let cone =
        |plane: Plane| plane_cone(plane, [0., 0., 0.], [0., 0., 1.], 1., 1., default_options());
    // Radius grows linearly with height: r(z) = z for a unit cone.
    for height in [0.25, 0.5, 0.75, 1.] {
        let report = cone(z_plane(height)).unwrap();
        assert_eq!(report.coverage, Coverage::Complete);
        match &report.components[0] {
            AnalyticSsComponent::Circle { center, radius, .. } => {
                assert_point(*center, [0., 0., height], 1e-15);
                assert_close(*radius, height, 1e-14, "cone section radius");
            }
            other => panic!("expected a circle, got {other:?}"),
        }
    }
    for height in [1.5, 2., -1.] {
        assert!(
            matches!(
                cone(z_plane(height)).unwrap().components[0],
                AnalyticSsComponent::Empty
            ),
            "height {height} should miss the finite cone"
        );
    }
    for (radius, height) in [(0., 1.), (1., 0.), (-1., 1.), (1., -1.), (f64::NAN, 1.)] {
        assert!(
            plane_cone(
                z_plane(0.5),
                [0., 0., 0.],
                [0., 0., 1.],
                radius,
                height,
                default_options()
            )
            .is_err()
        );
    }
}

#[test]
fn sphere_pairs_publish_tangent_point_circle_and_empty() {
    // Unit spheres at distance two are externally tangent.
    let report = sphere_sphere([0., 0., 0.], 1., [2., 0., 0.], 1., default_options()).unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    match &report.components[0] {
        AnalyticSsComponent::Point { point, contact } => {
            assert_point(*point, [1., 0., 0.], 1e-15);
            assert_eq!(*contact, Contact::Tangent { multiplicity: 2 });
        }
        other => panic!("expected a tangent point, got {other:?}"),
    }
    // Overlapping spheres intersect in the radical-plane circle.
    let report = sphere_sphere([0., 0., 0.], 2., [1., 0., 0.], 2., default_options()).unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    match &report.components[0] {
        AnalyticSsComponent::Circle {
            center,
            normal,
            radius,
        } => {
            assert_point(*center, [0.5, 0., 0.], 1e-15);
            assert_close(radius.abs(), 3.75f64.sqrt(), 1e-14, "radical circle radius");
            assert_close(normal[0].abs(), 1., 1e-14, "radical circle normal");
        }
        other => panic!("expected a radical circle, got {other:?}"),
    }
    // Separated spheres and one strictly inside the other.
    for (center, radius) in [([3., 0., 0.], 0.5), ([10., 0., 0.], 1.)] {
        let report = sphere_sphere([0., 0., 0.], 1., center, radius, default_options()).unwrap();
        assert_eq!(report.coverage, Coverage::Complete);
        assert!(matches!(report.components[0], AnalyticSsComponent::Empty));
    }
    // Coincident spheres retain their two-dimensional parameter domain.
    let report = sphere_sphere([0., 0., 0.], 2., [0., 0., 0.], 2., default_options()).unwrap();
    verify_complete_report(&report,false).unwrap();
    assert!(matches!(report.components.as_slice(),[AnalyticSsComponent::CoincidentSphere{radius:2.,..}]));
    assert_point(report.components[0].evaluate_at(0.25,1.).unwrap(), [0.,0.,2.],1e-15);
    for radius in [0., -1., f64::NAN] {
        assert!(sphere_sphere([0., 0., 0.], radius, [1., 0., 0.], 1., default_options()).is_err());
        assert!(sphere_sphere([0., 0., 0.], 1., [1., 0., 0.], radius, default_options()).is_err());
    }
}

#[test]
fn parallel_cylinder_pairs_publish_empty_coincident_generators() {
    let cylinder = |origin: [f64; 3], radius: f64| FiniteCylinder {
        origin,
        direction: [0., 0., 1.],
        radius,
        height: [-1., 1.],
    };
    // Equal-radius coincident walls retain their two-dimensional common band.
    let report = cylinder_cylinder(
        cylinder([0., 0., 0.], 1.),
        cylinder([0., 0., 0.], 1.),
        default_options(),
    )
    .unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    assert!(matches!(report.components.as_slice(),[AnalyticSsComponent::CoincidentBand{heights:[-1.,1.],radii:[1.,1.],..}]));
    for k in 0..=12 {
        let t=f64::from(k)/12.;
        let [x,y,z]=report.components[0].evaluate_at(t,t).unwrap();
        assert_close(x.hypot(y),1.,1e-14,"shared cylinder radius");
        assert_close(z,2.*t-1.,1e-14,"shared cylinder station");
    }
    // Clearly separated parallel cylinders miss.
    let report = cylinder_cylinder(
        cylinder([0., 0., 0.], 1.),
        cylinder([3., 0., 0.], 1.),
        default_options(),
    )
    .unwrap();
    assert!(matches!(report.components[0], AnalyticSsComponent::Empty));
    // Overlapping cross-sections produce two transverse generator lines.
    let report = cylinder_cylinder(
        cylinder([0., 0., 0.], 1.),
        cylinder([1.5, 0., 0.], 1.),
        default_options(),
    )
    .unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    assert_eq!(report.components.len(), 2);
    for component in &report.components {
        match component {
            AnalyticSsComponent::Line { start, end } => {
                assert_close(start[2], -1., 1e-14, "generator height");
                assert_close(end[2], 1., 1e-14, "generator height");
                // x = 0.75 and |y| = sqrt(1 - 0.75^2).
                assert_close(start[0], 0.75, 1e-14, "generator x");
                assert_close(
                    start[1].abs(),
                    (1f64 - 0.75f64 * 0.75).sqrt(),
                    1e-13,
                    "generator y",
                );
            }
            other => panic!("expected a generator line, got {other:?}"),
        }
    }
    // Perpendicular skew walls at distance two have one double contact.
    let skew = cylinder_cylinder(
        cylinder([0., 0., 0.], 1.),
        FiniteCylinder {
            origin: [0., 2., 0.],
            direction: [1., 0., 0.],
            radius: 1.,
            height: [-1., 1.],
        },
        default_options(),
    );
    let skew=skew.unwrap();
    assert_eq!(skew.coverage,Coverage::Complete);
    assert!(matches!(skew.components.as_slice(),[AnalyticSsComponent::Point{point:[0.,1.,0.],contact:Contact::Tangent{multiplicity:2}}]));
    for radius in [0., -1., f64::NAN] {
        assert!(
            cylinder_cylinder(
                cylinder([0., 0., 0.], radius),
                cylinder([3., 0., 0.], 1.),
                default_options()
            )
            .is_err()
        );
    }
}

#[test]
fn cone_pairs_and_tori_keep_unsupported_pairs_explicit() {
    let cone = |apex: [f64; 3]| FiniteCone {
        apex,
        axis: [0., 0., 1.],
        radius: 1.,
        height: 1.,
    };
    let report = cone_cone(cone([0., 0., 0.]), cone([5., 0., 0.]), default_options()).unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    assert!(matches!(report.components[0], AnalyticSsComponent::Empty));
    let overlapping = cone_cone(cone([0., 0., 0.]), cone([0., 0., 0.]), default_options()).unwrap();
    assert_eq!(overlapping.coverage,Coverage::Complete);
    assert!(matches!(overlapping.components.as_slice(),[AnalyticSsComponent::CoincidentBand{heights:[0.,1.],radii:[0.,1.],..}]));
    for k in 0..=20 {
        let t=f64::from(k)/20.;
        let [x,y,z]=overlapping.components[0].evaluate_at(t,t).unwrap();
        assert_close(x.hypot(y),z,1e-14,"shared cone generatrix");
    }
    assert!(
        cone_cone(
            FiniteCone {
                apex: [0., 0., 0.],
                axis: [0., 0., 1.],
                radius: 0.,
                height: 1.,
            },
            cone([1., 0., 0.]),
            default_options()
        )
        .is_err()
    );

    let report = torus_torus(
        [0., 0., 0.],
        2.,
        0.5,
        [10., 0., 0.],
        2.,
        0.5,
        default_options(),
    )
    .unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    assert!(matches!(report.components[0], AnalyticSsComponent::Empty));
    let overlapping = torus_torus(
        [0., 0., 0.],
        2.,
        0.5,
        [1., 0., 0.],
        2.,
        0.5,
        default_options(),
    )
    .unwrap();
    assert_eq!(overlapping.coverage, Coverage::Incomplete);
    assert_eq!(
        overlapping.unresolved[0].reason,
        UnresolvedReason::UnsupportedSurface
    );
    for (major, minor) in [(1., 2.), (2., 0.), (2., -0.5), (f64::NAN, 0.5)] {
        assert!(
            torus_torus(
                [0., 0., 0.],
                major,
                minor,
                [1., 0., 0.],
                2.,
                0.5,
                default_options()
            )
            .is_err()
        );
    }
}

#[test]
fn plane_torus_publishes_the_two_parallels_and_empty_misses() {
    let report=plane_torus(z_plane(0.),[0.;3],[0.,0.,1.],2.,0.5,default_options()).unwrap();
    assert_eq!(report.coverage,Coverage::Complete);
    assert_eq!(report.components.len(),2);
    for (component,expected) in report.components.iter().zip([1.5,2.5]) {
        let AnalyticSsComponent::Circle{center,normal,radius}=component else {panic!("{component:?}")};
        assert_point(*center,[0.;3],1e-15);
        assert_close(normal[2].abs(),1.,1e-15,"torus equator normal");
        assert_close(*radius,expected,1e-15,"torus profile intersection");
    }
    // Far away planes miss.
    let report = plane_torus(
        z_plane(5.),
        [0., 0., 0.],
        [0., 0., 1.],
        2.,
        0.5,
        default_options(),
    )
    .unwrap();
    assert!(matches!(report.components[0], AnalyticSsComponent::Empty));
    // At z=0.25 the two radial offsets are ±sqrt(0.5²−0.25²).
    let offset = plane_torus(
        z_plane(0.25),
        [0., 0., 0.],
        [0., 0., 1.],
        2.,
        0.5,
        default_options(),
    )
    .unwrap();
    assert_eq!(offset.coverage,Coverage::Complete);
    assert_eq!(offset.components.len(),2);
    for (component,sign) in offset.components.iter().zip([-1.,1.]) {
        let AnalyticSsComponent::Circle{center,radius,..}=component else {panic!("{component:?}")};
        assert_point(*center,[0.,0.,0.25],1e-15);
        assert_close(*radius,2.+sign*0.1875_f64.sqrt(),1e-15,"offset torus parallel");
    }
    for (major, minor) in [(0.5, 0.5), (2., 0.), (2., -1.), (f64::NAN, 0.5)] {
        assert!(
            plane_torus(
                z_plane(0.),
                [0., 0., 0.],
                [0., 0., 1.],
                major,
                minor,
                default_options()
            )
            .is_err()
        );
    }
}

#[test]
fn cylinder_sphere_pairs_publish_circle_and_empty_outcomes() {
    // A cylinder wall of radius one meets a concentric sphere of radius
    // two at z²=3. Both circles must be in the closed height interval.
    let report = cylinder_sphere(
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        [-2., 2.],
        [0., 0., 0.],
        2.,
        default_options(),
    )
    .unwrap();
    assert_eq!(report.coverage, Coverage::Complete);
    assert_eq!(report.components.len(),2);
    for (component,sign) in report.components.iter().zip([-1.,1.]) {
        let AnalyticSsComponent::Circle{center,normal,radius}=component else {panic!("{component:?}")};
        assert_point(*center,[0.,0.,sign*3_f64.sqrt()],1e-15);
        assert_close(normal[2].abs(),1.,1e-15,"cylinder/sphere normal");
        assert_close(*radius,1.,1e-15,"cylinder/sphere radius");
    }
    // Equal radii coalesce into one double circle.
    let equal = cylinder_sphere(
        [0., 0., 0.],
        [0., 0., 1.],
        1.,
        [-2., 2.],
        [0., 0., 0.],
        1.,
        default_options(),
    )
    .unwrap();
    assert_eq!(equal.coverage,Coverage::Complete);
    assert!(matches!(equal.components.as_slice(),[AnalyticSsComponent::TangentCircle{center,normal,radius:1.,multiplicity:2}]
        if *center==[0.;3] && *normal==[0.,0.,1.]));
    // Axially and radially separated pairs are Complete-empty.
    for center in [[0., 0., 10.], [10., 0., 0.]] {
        let report = cylinder_sphere(
            [0., 0., 0.],
            [0., 0., 1.],
            1.,
            [-2., 2.],
            center,
            2.,
            default_options(),
        )
        .unwrap();
        assert_eq!(report.coverage, Coverage::Complete);
        assert!(matches!(report.components[0], AnalyticSsComponent::Empty));
    }
    for (cyl_radius, sphere_radius) in [(0., 0.5), (1., 0.), (-1., 0.5), (1., -0.5)] {
        assert!(
            cylinder_sphere(
                [0., 0., 0.],
                [0., 0., 1.],
                cyl_radius,
                [-2., 2.],
                [0., 0., 0.],
                sphere_radius,
                default_options()
            )
            .is_err()
        );
    }
}

#[test]
fn coverage_verifier_audits_complete_empty_and_incomplete_reports() {
    let circle = plane_sphere(z_plane(0.), [0., 0., 0.], 2., default_options()).unwrap();
    let audit = verify_complete_report(&circle, false).unwrap();
    assert!(audit.complete);
    assert_eq!(audit.component_count, 1);
    assert_eq!(audit.unresolved_count, 0);
    assert!(audit.notes.is_empty());
    // Non-empty Complete reports record their strata search work.
    let audit = verify_complete_with_strata(&circle, false, true).unwrap();
    assert!(audit.notes.contains(&"strata_work_recorded"));

    // The analytic empty result carries an explicit Empty stratum, so it is a
    // complete non-empty component list for the verifier.
    let empty = plane_sphere(z_plane(5.), [0., 0., 0.], 2., default_options()).unwrap();
    assert!(matches!(empty.components[0], AnalyticSsComponent::Empty));
    assert!(verify_complete_report(&empty, false).is_ok());
    // A truly empty component list needs explicit admission.
    let truly_empty: Report<CurvePlaneComponent> = Report {
        components: Vec::new(),
        unresolved: Vec::new(),
        boxes_visited: 1,
        bernstein_excluded: 0,
        coverage: Coverage::Complete,
    };
    assert!(verify_complete_report(&truly_empty, false).is_err());
    let audit = verify_complete_report(&truly_empty, true).unwrap();
    assert!(audit.notes.contains(&"empty_intersection_admitted"));

    // Insufficient work for the finite crossed-cylinder arrangement
    // must leave the original domain and a typed reason.
    let incomplete = cylinder_cylinder(
        FiniteCylinder{origin:[0.;3], direction:[0.,0.,1.], radius:1., height:[-1.,1.]},
        FiniteCylinder{origin:[0.,0.25,0.], direction:[1.,0.,0.], radius:1., height:[-1.,1.]},
        Options{max_boxes:1,..default_options()},
    ).unwrap();
    assert_eq!(incomplete.unresolved[0].reason,UnresolvedReason::BudgetExceeded);
    assert_eq!(incomplete.coverage, Coverage::Incomplete);
    let audit = verify_incomplete_refusal(&incomplete).unwrap();
    assert!(!audit.complete);
    assert_eq!(audit.unresolved_count, 1);
    assert!(audit.notes.contains(&"typed_refusal_ok"));
    // The orientation-free torus query leaves both normalized charts
    // unresolved. A missing chart remains an audit failure.
    let torus_refusal = torus_torus(
        [0., 0., 0.],
        2.,
        0.5,
        [0.5, 0., 0.],
        2.,
        0.5,
        default_options(),
    )
    .unwrap();
    assert_eq!(torus_refusal.coverage, Coverage::Incomplete);
    assert_eq!(torus_refusal.unresolved[0].parameter_box,vec![0.,1.,0.,1.,0.,1.,0.,1.]);
    verify_incomplete_refusal(&torus_refusal).unwrap();
    let mut missing_chart=torus_refusal;
    missing_chart.unresolved[0].parameter_box.clear();
    assert!(verify_incomplete_refusal(&missing_chart).is_err());
    // A Complete report cannot pass the negative verifier.
    assert!(verify_incomplete_refusal(&circle).is_err());
    // An Incomplete report without unresolved boxes is internally inconsistent.
    let fake: Report<AnalyticSsComponent> = Report {
        components: Vec::new(),
        unresolved: Vec::new(),
        boxes_visited: 0,
        bernstein_excluded: 0,
        coverage: Coverage::Incomplete,
    };
    assert!(verify_incomplete_refusal(&fake).is_err());
    // Complete reports with deferred work are rejected by the positive verifier.
    let fake: Report<AnalyticSsComponent> = Report {
        components: Vec::new(),
        unresolved: Vec::new(),
        boxes_visited: 0,
        bernstein_excluded: 0,
        coverage: Coverage::NumericallyResolved,
    };
    assert!(verify_complete_report(&fake, true).is_err());
    let fake: Report<AnalyticSsComponent> = Report {
        components: circle.components.clone(),
        unresolved: Vec::new(),
        boxes_visited: 0,
        bernstein_excluded: 0,
        coverage: Coverage::Complete,
    };
    assert!(verify_complete_with_strata(&fake, false, true).is_err());
}

#[test]
fn uv_arrangement_and_lifted_lift_audits_are_checked() {
    // Freeform arrangements are outside the Complete matrix.
    assert!(verify_uv_arrangement_coverage(true, 4, 3, 0, true).is_err());
    // Complete classification must expose a cell stratum.
    assert!(verify_uv_arrangement_coverage(true, 4, 0, 0, false).is_err());
    let audit = verify_uv_arrangement_coverage(true, 4, 2, 1, false).unwrap();
    assert!(audit.complete);
    assert!(audit.notes.contains(&"uv_arrangement_strata_ok"));
    assert!(audit.notes.contains(&"uv_holes_present"));
    let audit = verify_uv_arrangement_coverage(false, 0, 0, 0, false).unwrap();
    assert!(!audit.complete);
    assert!(audit.notes.contains(&"uv_incomplete_typed"));

    let context = cad_predicates::ToleranceContext::default_valid();
    let certificate = certify_lifted_uv_coverage(&context, 4, 8, 8, 3, true, 100).unwrap();
    assert!(certificate.complete);
    assert_eq!(certificate.primitive_count, 4);
    assert_eq!(certificate.context, context.spec_identity());
    // Missing strata are refused.
    assert!(certify_lifted_uv_coverage(&context, 0, 1, 2, 1, true, 100).is_err());
    assert!(certify_lifted_uv_coverage(&context, 1, 0, 2, 1, true, 100).is_err());
    assert!(certify_lifted_uv_coverage(&context, 4, 8, 7, 3, true, 100).is_err());
    assert!(certify_lifted_uv_coverage(&context, 4, 8, 8, 0, true, 100).is_err());
    assert!(certify_lifted_uv_coverage(&context, 4, 8, 8, 3, false, 100).is_err());
    // The finite resource budget is a distinct typed refusal.
    let error = certify_lifted_uv_coverage(&context, 4, 8, 8, 3, true, 2).unwrap_err();
    assert_eq!(error.code, "BREP_TRIM_RESOURCE_LIMIT");
}

#[test]
fn g6_positive_cell_predicates_admit_only_the_frozen_matrix() {
    let cubic = cubic_graph_patch();
    assert!(is_uniform_bicubic_positive(&cubic));
    assert!(is_bezier_le3_positive(&cubic));
    let quadratic = bezier_patch(
        (0..3)
            .map(|i| {
                (0..3)
                    .map(|j| [i as f64 * 0.5, j as f64 * 0.5, (i + j) as f64 * 0.1])
                    .collect()
            })
            .collect(),
    );
    assert!(is_bezier_le3_positive(&quadratic));
    assert!(!is_uniform_bicubic_positive(&quadratic));
    // Weighted, periodic, higher-degree and multi-span patches are outside.
    let mut weighted = cubic.clone();
    weighted.weights[1][1] = 2.;
    assert!(!is_bezier_le3_positive(&weighted));
    let mut periodic = cubic.clone();
    periodic.periodic_u = true;
    assert!(!is_bezier_le3_positive(&periodic));
    let quartic = bezier_patch(
        (0..5)
            .map(|i| {
                (0..5)
                    .map(|j| [i as f64 * 0.25, j as f64 * 0.25, 0.])
                    .collect()
            })
            .collect(),
    );
    assert!(!is_bezier_le3_positive(&quartic));
    let multi_span = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 0.5, 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: (0..4)
            .map(|i| {
                (0..3)
                    .map(|j| vec![i as f64 * 0.25, j as f64 * 0.5, 0.])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 3]; 4],
        periodic_u: false,
        periodic_v: false,
    };
    assert!(positive_multispan_graph(&multi_span));

    // Rational weight bounds accept a small positive spread and reject the rest.
    let mut rational = quadratic.clone();
    rational.weights = vec![
        vec![1., 1.25, 1.5],
        vec![1., 1.25, 1.5],
        vec![1., 1.25, 1.5],
    ];
    assert_eq!(rational_weight_bounds(&rational), Some((1., 1.5)));
    let flat = quadratic.clone();
    assert_eq!(rational_weight_bounds(&flat), None);
    let mut out_of_range = rational.clone();
    out_of_range.weights[0][0] = 0.1;
    assert_eq!(rational_weight_bounds(&out_of_range), None);
    let mut too_wide = rational.clone();
    too_wide.weights = vec![
        vec![0.5, 0.5, 0.5],
        vec![0.5, 0.5, 0.5],
        vec![4.5, 4.5, 4.5],
    ];
    assert_eq!(rational_weight_bounds(&too_wide), None);
    // Fixed-axis weight constancy.
    let row_constant = Surface {
        weights: vec![vec![1., 2., 3.], vec![1., 2., 3.], vec![1., 2., 3.]],
        ..quadratic.clone()
    };
    assert!(rational_weights_constant_on_fixed_axis(&row_constant, true));
    assert!(!rational_weights_constant_on_fixed_axis(
        &row_constant,
        false
    ));
    let column_constant = Surface {
        weights: vec![vec![1., 1., 1.], vec![2., 2., 2.], vec![3., 3., 3.]],
        ..quadratic.clone()
    };
    assert!(rational_weights_constant_on_fixed_axis(
        &column_constant,
        false
    ));
    assert!(!rational_weights_constant_on_fixed_axis(
        &column_constant,
        true
    ));
}

#[test]
fn g6_geometry_helpers_recover_planes_graphs_and_bboxes() {
    let flat = plane_patch(2.);
    let (min, max) = bbox(&flat);
    assert_eq!(min, [0., 0., 2.]);
    assert_eq!(max, [1., 1., 2.]);
    let (origin, normal) = planar_support(&flat, 1e-12).unwrap();
    assert_eq!(origin, [0., 0., 2.]);
    assert_close(normal[2].abs(), 1., 1e-15, "planar support normal");
    // A genuinely curved patch has no supporting plane.
    assert!(planar_support(&cubic_graph_patch(), 1e-12).is_none());
    // A collinear control net still has no plane.
    let collinear = bezier_patch(vec![
        vec![[0., 0., 0.], [1., 0., 0.]],
        vec![[2., 0., 0.], [3., 0., 0.]],
    ]);
    assert!(planar_support(&collinear, 1e-12).is_none());

    // Affine graph projection holds for a plane and for the z-graph patch.
    assert!(affine_graph_projection(&plane_patch(0.), 1e-12));
    assert!(affine_graph_projection(&cubic_graph_patch(), 1e-12));
    let warped = bezier_patch(vec![
        vec![[0., 0., 0.], [0., 1., 0.], [0., 2., 0.]],
        vec![[1., 0., 0.], [1., 1., 0.], [4., 2., 0.]],
        vec![[2., 0., 0.], [2., 1., 0.], [2., 2., 0.]],
    ]);
    assert!(!affine_graph_projection(&warped, 1e-12));

    // Affine UV preimages on the plane patch.
    let uv = affine_plane_uv(&flat, [0.25, 0.75, 2.], 1e-12).unwrap();
    assert_eq!(uv, Some([0.25, 0.75]));
    assert_eq!(affine_plane_uv(&flat, [1.5, 0.5, 2.], 1e-12).unwrap(), None);
    assert_eq!(
        affine_plane_uv(&flat, [0.25, 0.75, 3.], 1e-12).unwrap(),
        None
    );
    let collapsed = bezier_patch(vec![
        vec![[0., 0., 0.], [0., 0., 0.]],
        vec![[0., 0., 0.], [0., 0., 0.]],
    ]);
    assert_eq!(
        affine_plane_uv(&collapsed, [0., 0., 0.], 1e-12).unwrap(),
        None
    );

    // Endpoint domain classification.
    assert_eq!(
        uv_location([0., 0.5], 1e-12).unwrap(),
        IsoEndpointLocation::UMin
    );
    assert_eq!(
        uv_location([1., 0.5], 1e-12).unwrap(),
        IsoEndpointLocation::UMax
    );
    assert_eq!(
        uv_location([0.5, 0.], 1e-12).unwrap(),
        IsoEndpointLocation::VMin
    );
    assert_eq!(
        uv_location([0.5, 1.], 1e-12).unwrap(),
        IsoEndpointLocation::VMax
    );
    assert_eq!(
        uv_location([0.5, 0.5], 1e-12).unwrap(),
        IsoEndpointLocation::Interior
    );
    assert!(uv_location([0., 0.], 1e-12).is_err());
    assert!(uv_location([1., 1.], 1e-12).is_err());

    // G6 Complete builders stay Complete-empty for an empty query.
    let empty: Report<G6Component> = complete_empty();
    assert_eq!(empty.coverage, Coverage::Complete);
    assert!(verify_complete_report(&empty, true).unwrap().complete);
}

#[test]
fn curve_line_helpers_stay_within_the_curve_contract() {
    let curve = line_curve([0., 0., 0.], [1., 2., 0.]);
    curve.validate().unwrap();
    assert_eq!(curve.domain(), [0., 1.]);
    assert_eq!(curve.evaluate(0.5).unwrap().point, vec![0.5, 1., 0.]);
}

#[cfg(feature = "codec")]
mod codec_contracts {
    use nurbs_intersect::analytic_ss::complete_line_plane;
    use nurbs_intersect::{
        Coverage, CurvePlaneComponent, Options, Plane, Report, Unresolved, UnresolvedReason,
    };
    use value_codec::{Deserialize, Serialize};

    #[test]
    fn plane_and_options_round_trip_through_the_host_codec() {
        let plane = Plane {
            normal: [0., 0., 1.],
            offset: 2.5,
        };
        let value = plane.to_value();
        assert_eq!(value["offset"].as_f64(), Some(2.5));
        assert_eq!(value["normal"].as_array().unwrap().len(), 3);
        let restored = Plane::from_value(value).unwrap();
        assert_eq!(restored.normal, plane.normal);
        assert_eq!(restored.offset, plane.offset);

        let options = Options {
            distance_tolerance: 1e-7,
            parameter_tolerance: 1e-8,
            max_depth: 12,
            max_boxes: 99,
        };
        let value = options.to_value();
        assert_eq!(value["maxDepth"].as_u64(), Some(12));
        assert_eq!(value["maxBoxes"].as_u64(), Some(99));
        let restored = Options::from_value(value).unwrap();
        assert_eq!(restored.distance_tolerance, 1e-7);
        assert_eq!(restored.parameter_tolerance, 1e-8);
        assert_eq!(restored.max_depth, 12);
        assert_eq!(restored.max_boxes, 99);
        // Partial objects fall back to the documented defaults field by field.
        let partial = value_codec::json!({"maxBoxes": 5, "distanceTolerance": 1e-6});
        let restored = Options::from_value(partial).unwrap();
        assert_eq!(restored.max_boxes, 5);
        assert_eq!(restored.distance_tolerance, 1e-6);
        assert_eq!(
            restored.parameter_tolerance,
            Options::default().parameter_tolerance
        );
        assert_eq!(restored.max_depth, Options::default().max_depth);
        // Non-object and malformed fields are typed errors.
        assert!(Options::from_value(value_codec::json!("not-an-object")).is_err());
        assert!(Options::from_value(value_codec::json!({"maxDepth": "many"})).is_err());
        assert!(Plane::from_value(value_codec::json!({"normal": [0., 0., 1.]})).is_err());
        assert!(
            Plane::from_value(value_codec::json!({"normal": [0., 0., 1.], "offset": "x"})).is_err()
        );
    }

    #[test]
    fn report_and_component_wire_shape_is_stable() {
        let complete = complete_line_plane(
            [0., 0., -1.],
            [0., 0., 1.],
            Plane {
                normal: [0., 0., 1.],
                offset: 0.,
            },
            Options::default(),
        )
        .unwrap();
        let value = complete.to_value();
        assert_eq!(value["coverage"].as_str(), Some("complete"));
        assert_eq!(
            value["evidence"].as_str(),
            Some("analytic_coverage_certified")
        );
        assert_eq!(value["permitsTopologyChange"].as_bool(), Some(false));
        assert_eq!(value["boxesVisited"].as_u64(), Some(1));
        let components = value["components"].as_array().unwrap();
        assert_eq!(components.len(), 1);
        assert_eq!(components[0]["kind"].as_str(), Some("point"));
        assert_eq!(
            components[0]["curve"]["contact"].as_str(),
            Some("transverse")
        );
        assert_eq!(components[0]["curve"]["multiplicity"].as_u64(), Some(1));
        assert_eq!(components[0]["curve"]["parameter"].as_f64(), Some(0.5));

        // An Incomplete report serializes its typed reason into the host wire.
        let incomplete: Report<CurvePlaneComponent> = Report {
            components: Vec::new(),
            unresolved: vec![Unresolved {
                parameter_box: vec![0., 1.],
                reason: UnresolvedReason::BudgetExceeded,
            }],
            boxes_visited: 3,
            bernstein_excluded: 2,
            coverage: Coverage::Incomplete,
        };
        let value = incomplete.to_value();
        assert_eq!(value["coverage"].as_str(), Some("incomplete"));
        assert_eq!(value["evidence"].as_str(), Some("incomplete"));
        assert_eq!(value["boxesVisited"].as_u64(), Some(3));
        assert_eq!(value["bernsteinExcluded"].as_u64(), Some(2));
        let unresolved = value["unresolved"].as_array().unwrap();
        assert_eq!(unresolved.len(), 1);
        assert_eq!(unresolved[0]["reason"].as_str(), Some("budget_exceeded"));
        assert_eq!(unresolved[0]["parameterBox"].as_array().unwrap().len(), 2);

        // Every reason maps to a stable snake_case host label.
        for (reason, label) in [
            (UnresolvedReason::BudgetExceeded, "budget_exceeded"),
            (
                UnresolvedReason::TangencyOrMultipleRoot,
                "tangency_or_multiple_root",
            ),
            (UnresolvedReason::NearCoincidence, "near_coincidence"),
            (UnresolvedReason::BoundaryCrossing, "boundary_crossing"),
            (UnresolvedReason::UnsupportedSurface, "unsupported_surface"),
            (UnresolvedReason::CoincidentTrim, "coincident_trim"),
        ] {
            let unresolved = Unresolved {
                parameter_box: vec![0.25],
                reason,
            };
            assert_eq!(unresolved.to_value()["reason"].as_str(), Some(label));
        }
    }
}
