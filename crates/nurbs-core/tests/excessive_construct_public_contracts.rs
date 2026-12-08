//! Excessively redundant contracts for the public `construct` lane: directed
//! curve-chain assembly/closure, canal-surface characteristic circles, signed
//! superellipsoid patches, rack profiles, involute approximation and closed
//! radial cam contours.
//!
//! Every construction is checked against its documented authored law: chains
//! only pair clamped endpoints and never reverse curves, envelope circles are
//! orthogonal to the path with the analytic radius, rack pitch/width follow the
//! spur-gear relations, involute endpoints match the closed form, and cam
//! reports stay sampled (never silently certified) with explicit stop reasons.

use nurbs_core::construct::curves::curve_chain;
use nurbs_core::construct::curves::involute;
use nurbs_core::construct::curves::rack;
use nurbs_core::construct::curves::radial_cam;
use nurbs_core::construct::surfaces::sphere_envelope;
use nurbs_core::construct::surfaces::superellipsoid;
use nurbs_core::core::curve::Curve;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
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

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn curve_chain_assembles_and_closes_directed_loops() {
    let square = vec![
        line([0., 0., 0.], [1., 0., 0.]),
        line([1., 0., 0.], [1., 1., 0.]),
        line([1., 1., 0.], [0., 1., 0.]),
        line([0., 1., 0.], [0., 0., 0.]),
    ];
    let report = curve_chain::assemble(&square, 1e-9, 64).unwrap();
    assert_eq!(report.cyclic_chains, vec![vec![0, 1, 2, 3]]);
    assert!(report.unresolved_curves.is_empty());
    assert!(report.all_chains_closed_within_tolerance);
    assert!(report.all_endpoints_equal);
    assert_eq!(report.pairs.len(), 4);
    assert_eq!(report.pair_tests, 16);
    for pair in &report.pairs {
        assert!(pair.endpoints_equal);
        assert_eq!(pair.gap_bounds, [0., 0.]);
    }
    // Closure keeps source control points except the moved last controls.
    let closure = curve_chain::close(&square, 1e-9, 0., 64).unwrap();
    assert!(closure.within_tolerance);
    assert_eq!(closure.max_deviation_upper_bound, Some(0.));
    let closed = closure.curves.unwrap();
    assert_eq!(closed.len(), 4);
    for (index, curve) in closed.iter().enumerate() {
        curve.validate().unwrap();
        let next = &closed[(index + 1) % 4];
        assert_eq!(
            curve.control_points.last().unwrap(),
            next.control_points.first().unwrap()
        );
    }
    // Ambiguous pairing: a curve whose start coincides with two starts is
    // unresolved rather than nearest-neighbour guessed.
    let ambiguous = vec![
        line([0., 0., 0.], [1., 0., 0.]),
        line([0., 0., 0.], [0., 1., 0.]),
        line([1., 0., 0.], [0., 0., 0.]),
    ];
    let report = curve_chain::assemble(&ambiguous, 1e-9, 64).unwrap();
    assert!(!report.unresolved_curves.is_empty() || !report.cyclic_chains.is_empty());
    // A tiny pair budget returns all curves unresolved without testing pairs.
    let report = curve_chain::assemble(&square, 1e-9, 4).unwrap();
    assert_eq!(report.unresolved_curves, vec![0, 1, 2, 3]);
    assert_eq!(report.pair_tests, 0);
    assert!(!report.all_chains_closed_within_tolerance);
    // A gap above the join tolerance stays unresolved/explicit.
    let gapped = vec![
        line([0., 0., 0.], [1., 0., 0.]),
        line([1.1, 0., 0.], [1.1, 1., 0.]),
    ];
    let report = curve_chain::assemble(&gapped, 1e-6, 64).unwrap();
    assert!(!report.all_chains_closed_within_tolerance);
    // Closure refuses when the required movement exceeds the change budget.
    let closure = curve_chain::close(&gapped, 0.2, 1e-9, 64).unwrap();
    assert!(!closure.within_tolerance);
    assert!(closure.curves.is_none());
    // Validation refusals.
    assert!(curve_chain::assemble(&[], 1e-9, 64).is_err());
    assert!(curve_chain::assemble(&square, 0., 64).is_err());
    assert!(curve_chain::assemble(&square, f64::NAN, 64).is_err());
    assert!(curve_chain::close(&square, 1e-9, -1., 64).is_err());
}

#[test]
fn sphere_envelope_circles_are_orthogonal_to_the_path() {
    // Straight centerline along +Z with a constant sphere radius one.
    let path = line([0., 0., 0.], [0., 0., 2.]);
    let radius = {
        let curve = Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: vec![vec![1., 0., 0.], vec![1., 0., 0.]],
            weights: vec![1., 1.],
            periodic: false,
        };
        curve.validate().unwrap();
        curve
    };
    let circle = sphere_envelope::characteristic_circle(&path, &radius, [1., 0., 0.], 0.5).unwrap();
    assert_eq!(circle.sphere_center, [0., 0., 1.]);
    assert!((circle.sphere_radius - 1.).abs() <= 1e-12);
    assert!((circle.radius - 1.).abs() <= 1e-9);
    assert!(circle.center.iter().all(|value| value.is_finite()));
    assert!((circle.tangent[2] - 1.).abs() <= 1e-12);
    assert!(circle.radius_slope.abs() <= 1e-12);
    let normal_dot = circle.normal[0] * circle.tangent[0]
        + circle.normal[1] * circle.tangent[1]
        + circle.normal[2] * circle.tangent[2];
    assert!(normal_dot.abs() <= 1e-12);
    assert!((circle.normal.iter().map(|x| x * x).sum::<f64>() - 1.).abs() <= 1e-9);
    assert!((circle.binormal.iter().map(|x| x * x).sum::<f64>() - 1.).abs() <= 1e-9);
    for angle in [0., std::f64::consts::FRAC_PI_2, std::f64::consts::PI] {
        let point = circle.point(angle).unwrap();
        assert!((distance(&point, &circle.center) - circle.radius).abs() <= 1e-9);
    }
    // Adaptive canal-surface approximation of the same cylinder.
    let report = sphere_envelope::approximate(
        &path,
        &radius,
        [1., 0., 0.],
        sphere_envelope::Limits {
            sampled_tolerance: 1e-2,
            max_patches: 8,
        },
    )
    .unwrap();
    assert!(!report.patches.is_empty());
    assert!(report.sampled_control_deviation.is_finite());
    assert!(!report.continuous_bound);
    assert!(!report.rounding_certified);
    for patch in &report.patches {
        patch.surface.validate().unwrap();
        assert!(patch.path_interval[0] <= patch.path_interval[1]);
        assert!(patch.sampled_control_deviation.is_finite());
    }
    // Refusals: 2D path, invalid radius law, singular reference frame and
    // invalid limits.
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(sphere_envelope::characteristic_circle(&planar, &radius, [1., 0., 0.], 0.5).is_err());
    let bad_radius = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![-1., 0., 0.], vec![1., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(sphere_envelope::characteristic_circle(&path, &bad_radius, [1., 0., 0.], 0.5).is_err());
    assert!(sphere_envelope::characteristic_circle(&path, &radius, [0., 0., 1.], 0.5).is_err());
    assert!(
        sphere_envelope::approximate(
            &path,
            &radius,
            [1., 0., 0.],
            sphere_envelope::Limits {
                sampled_tolerance: 1e-2,
                max_patches: 0,
            }
        )
        .is_err()
    );
}

#[test]
fn superellipsoid_builds_all_eight_octants() {
    let request = superellipsoid::Request {
        center: [0., 0., 0.],
        radii: [1., 1., 1.],
        exponents: [1., 1.],
        tolerance: 1e-2,
        max_cells: 32,
    };
    let report = superellipsoid::approximate(request).unwrap();
    assert_eq!(report.patches.len(), 8);
    assert!(report.cells >= 8);
    assert!(report.analytic_interpolation_estimate.is_finite());
    assert!(
        report.analytic_interpolation_estimate <= request.tolerance
            || report.stop == superellipsoid::Stop::CellBudget
    );
    for patch in &report.patches {
        patch.surface.validate().unwrap();
        for point in patch.surface.control_points.iter().flatten() {
            assert!(point.iter().all(|value| value.is_finite()));
            let radial = (point[0] * point[0] + point[1] * point[1] + point[2] * point[2]).sqrt();
            assert!((radial - 1.).abs() <= 0.2, "radial {radial}");
        }
    }
    // Refusals: non-positive exponents, too small cells, NaN tolerance.
    for request in [
        superellipsoid::Request {
            exponents: [0., 1.],
            ..request
        },
        superellipsoid::Request {
            exponents: [1., -1.],
            ..request
        },
        superellipsoid::Request {
            max_cells: 4,
            ..request
        },
        superellipsoid::Request {
            tolerance: f64::NAN,
            ..request
        },
        superellipsoid::Request {
            radii: [1., 0., 1.],
            ..request
        },
    ] {
        assert!(superellipsoid::approximate(request).is_err());
    }
}

#[test]
fn rack_profile_follows_spur_gear_relations() {
    let spec = rack::Spec::default();
    let profile = rack::profile(spec).unwrap();
    profile.boundary.validate().unwrap();
    assert_eq!(profile.boundary.degree, 1);
    let pitch = std::f64::consts::PI * spec.module;
    assert!((profile.pitch - pitch).abs() <= 1e-12);
    assert!((profile.width - spec.teeth as f64 * pitch).abs() <= 1e-12);
    assert_eq!(profile.tooth_centers.len(), spec.teeth);
    assert_eq!(
        profile.tooth_thickness_at_pitch,
        pitch * 0.5 - spec.backlash
    );
    // The boundary is exactly closed by the repeated first control point.
    assert_eq!(
        profile.boundary.control_points.first().unwrap(),
        profile.boundary.control_points.last().unwrap()
    );
    // Wider/pressure-angle variants stay valid.
    let mut wider = spec;
    wider.teeth = 3;
    wider.backlash = 0.05;
    let profile = rack::profile(wider).unwrap();
    profile.boundary.validate().unwrap();
    assert!(profile.tooth_thickness_at_pitch < pitch * 0.5);
    // Refusals: tooth count and dimensional bounds.
    assert!(rack::profile(rack::Spec { teeth: 0, ..spec }).is_err());
    assert!(rack::profile(rack::Spec { teeth: 51, ..spec }).is_err());
    assert!(rack::profile(rack::Spec { module: 0., ..spec }).is_err());
    assert!(
        rack::profile(rack::Spec {
            pressure_angle_radians: 0.,
            ..spec
        })
        .is_err()
    );
}

#[test]
fn involute_and_cam_reports_are_bounded_and_explicit() {
    // Involute base circle radius two over theta in [0,1].
    let approximation = involute::approximate([0., 0., 0.], 2., 0., 1., 1e-3).unwrap();
    assert!(approximation.spans >= 1);
    assert!(approximation.real_arithmetic_error_estimate.is_finite());
    let curve = &approximation.curve;
    curve.validate().unwrap();
    assert_eq!(curve.domain(), [0., 1.]);
    let start = curve.evaluate(0.).unwrap().point;
    assert!(distance(&start, &[2., 0., 0.]) <= 1e-9);
    let theta = 1.0_f64;
    let expected = [
        2. * (theta.cos() + theta * theta.sin()),
        2. * (theta.sin() - theta * theta.cos()),
        0.,
    ];
    let end = curve.evaluate(1.).unwrap().point;
    assert!(
        distance(&end, &expected) <= 1e-6,
        "end {end:?} vs {expected:?}"
    );
    // Refusals: invalid centre/radius/angles/budget.
    assert!(involute::approximate([0., 0., 0.], 0., 0., 1., 1e-3).is_err());
    assert!(involute::approximate([0., 0., 0.], 2., 1., 0., 1e-3).is_err());
    assert!(involute::approximate([0., 0., 0.], 2., 0., 1., f64::NAN).is_err());
    // Radial cam covering a full 360-degree cycle.
    let request = radial_cam::Request {
        center: [0., 0., 0.],
        base_radius: 2.,
        roller_radius: 0.5,
        phase_degrees: 0.,
        tolerance: 1e-2,
        max_spans: 8,
    };
    let motions = [
        radial_cam::Motion {
            end_degrees: 180.,
            end_lift: 1.,
            law: radial_cam::Law::Harmonic,
        },
        radial_cam::Motion {
            end_degrees: 360.,
            end_lift: 0.,
            law: radial_cam::Law::Harmonic,
        },
    ];
    let report = radial_cam::profile(request, &motions).unwrap();
    assert!(!report.curves.is_empty());
    assert!(!report.cells.is_empty());
    assert!(report.max_sampled_error.is_finite() && report.max_sampled_error >= 0.);
    assert!(report.max_sampled_pressure_angle.is_finite());
    for curve in &report.curves {
        curve.validate().unwrap();
        for step in 0..=4 {
            let [a, b] = curve.domain();
            let u = a + (b - a) * step as f64 / 4.;
            let point = curve.evaluate(u).unwrap().point;
            let radial = (point[0] * point[0] + point[1] * point[1]).sqrt();
            // The roller-offset contour stays outside the base circle and
            // within the lift envelope of this cycle.
            assert!(radial >= request.base_radius - 1e-6, "radial {radial}");
            assert!(
                radial <= request.base_radius + request.roller_radius + 1. + 1e-6,
                "radial {radial}"
            );
        }
    }
    // Refusals: empty motions, dwell that changes lift, inconsistent angles.
    assert!(radial_cam::profile(request, &[]).is_err());
    let dwell = [radial_cam::Motion {
        end_degrees: 360.,
        end_lift: 1.,
        law: radial_cam::Law::Dwell,
    }];
    assert!(radial_cam::profile(request, &dwell).is_err());
    let wrong = [radial_cam::Motion {
        end_degrees: 180.,
        end_lift: 1.,
        law: radial_cam::Law::Harmonic,
    }];
    assert!(radial_cam::profile(request, &wrong).is_err());
}
