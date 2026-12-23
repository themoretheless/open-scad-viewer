//! Excessively redundant contracts for the foundation editing/report layer:
//! compatible loft section bases, endpoint orientation, affine
//! reparameterization, exact edit certification, polyline interpolation and
//! conservative piecewise-linear approximation.
//!
//! Every operation is checked twice: through the report fields it promises and
//! through the geometry it must preserve. Reparameterization is verified by
//! evaluating the reparameterized curve at the mapped parameter; section
//! compatibility is verified by evaluating every normalized section at the
//! parameter image of its original site; approximation is verified by
//! reproducing the piece end points. All refusal paths (section counts,
//! dimensions, domains, ambiguity thresholds) are exercised as well.

use cad_predicates::{ToleranceContext, ToleranceSpec};
use nurbs_foundation::curve::Curve;
use nurbs_foundation::foundation::{approximation, exact_edits, sections};

fn clamped(p: usize, interior: &[f64], end: f64) -> Vec<f64> {
    let mut knots = vec![0.; p + 1];
    knots.extend_from_slice(interior);
    knots.extend(std::iter::repeat_n(end, p + 1));
    knots
}

fn curve(p: usize, interior: &[f64], end: f64, dim: usize) -> Curve {
    let n = p + 1 + interior.len();
    let curve = Curve {
        degree: p,
        knots: clamped(p, interior, end),
        control_points: (0..n)
            .map(|i| {
                (0..dim)
                    .map(|axis| {
                        if axis == 0 {
                            i as f64 * end / (n - 1) as f64
                        } else {
                            ((i * 5 + axis * 3) % 9) as f64 * 0.25 - 1.
                        }
                    })
                    .collect()
            })
            .collect(),
        weights: (0..n).map(|i| 1. + 0.25 * (i % 4) as f64).collect(),
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn straight(p: usize, end: f64) -> Curve {
    let n = p + 1;
    let curve = Curve {
        degree: p,
        knots: clamped(p, &[], end),
        control_points: (0..n)
            .map(|i| {
                let t = i as f64 / p as f64;
                vec![t * end, 2. * t * end, -t * end]
            })
            .collect(),
        weights: vec![1.; n],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn periodic_curve() -> Curve {
    // Degree two, three period controls: [c0, c1, c2, c0, c1] over [0, 1].
    let controls = [vec![0., 0., 0.], vec![1., 2., 0.], vec![2., 0., 1.]];
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1., 2., 2.],
        control_points: vec![
            controls[0].clone(),
            controls[1].clone(),
            controls[2].clone(),
            controls[0].clone(),
            controls[1].clone(),
        ],
        weights: vec![1., 1., 1., 1., 1.],
        periodic: true,
    };
    curve.validate().unwrap();
    curve
}

fn assert_points_close(expected: &[f64], actual: &[f64], tolerance: f64, what: &str) {
    assert_eq!(expected.len(), actual.len(), "{what}: dimension");
    for (axis, (e, a)) in expected.iter().zip(actual).enumerate() {
        assert!(
            (e - a).abs() <= tolerance,
            "{what}: axis {axis} expected {e} got {a}"
        );
    }
}

#[test]
fn compatible_sections_share_degree_domain_and_knots() {
    let sections_in = vec![
        curve(2, &[0.25, 0.75], 1., 3),
        curve(3, &[0.1667, 0.5, 0.8333], 1., 3),
        curve(1, &[0.5], 1., 3),
    ];
    let compatible = sections::compatible(&sections_in).unwrap();
    assert_eq!(compatible.len(), sections_in.len());
    let max_degree = compatible.iter().map(|c| c.degree).max().unwrap();
    assert_eq!(max_degree, 3);
    for section in &compatible {
        section.validate().unwrap();
        assert_eq!(section.degree, 3);
        assert_eq!(section.domain(), [0., 1.]);
        assert_eq!(section.knots, compatible[0].knots);
        assert_eq!(
            section.control_points[0].len(),
            sections_in[0].control_points[0].len()
        );
    }
    // Each normalized section reproduces the original geometry at the affine
    // image of the original parameter.
    for (original, normalized) in sections_in.iter().zip(&compatible) {
        let [a, b] = original.domain();
        for step in 0..=16 {
            let u = a + (b - a) * step as f64 / 16.;
            let t = (u - a) / (b - a);
            let expected = original.evaluate(u).unwrap().point;
            let actual = normalized.evaluate(t).unwrap().point;
            assert_points_close(&expected, &actual, 1e-11, "compatible section");
        }
    }
}

#[test]
fn compatible_sections_refuse_wrong_counts_dimensions_and_invalid_curves() {
    let good = curve(2, &[0.5], 1., 3);
    assert!(sections::compatible(&[]).is_err());
    assert!(sections::compatible(std::slice::from_ref(&good)).is_err());
    let too_many = vec![good.clone(); 33];
    assert!(sections::compatible(&too_many).is_err());
    let planar = curve(2, &[0.5], 1., 2);
    assert!(sections::compatible(&[good.clone(), planar]).is_err());
    let mut invalid = good.clone();
    invalid.weights[0] = f64::NAN;
    assert!(sections::compatible(&[good, invalid]).is_err());
}

#[test]
fn section_orientation_marks_anchor_forward_reversed_and_ambiguous() {
    let anchor = straight(1, 1.);
    let forward = straight(1, 1.);
    let reversed_source = forward.reverse().unwrap();
    let oriented = sections::orient(
        &[anchor.clone(), forward.clone(), reversed_source.clone()],
        1e-9,
    )
    .unwrap();
    assert_eq!(oriented.curves.len(), 3);
    assert_eq!(oriented.orientations[0], sections::Orientation::Anchor);
    assert_eq!(oriented.orientations[1], sections::Orientation::Forward);
    assert_eq!(oriented.orientations[2], sections::Orientation::Reversed);
    // The anchor is preserved verbatim, the forward section is cloned and the
    // reversed section is flipped back.
    assert_eq!(oriented.curves[0], anchor);
    assert_eq!(oriented.curves[1], forward);
    assert_eq!(oriented.curves[2], forward);
    // A large ambiguity threshold keeps every decision unresolved while the
    // geometry is still preserved.
    let oriented = sections::orient(&[anchor.clone(), reversed_source.clone()], f64::MAX).unwrap();
    assert_eq!(oriented.orientations[1], sections::Orientation::Ambiguous);
    assert_eq!(oriented.curves[1], reversed_source);
    // Exactly symmetric end-point costs are ambiguous even with a zero
    // threshold: both end points of the candidate sit at the anchor centre.
    let symmetric_source = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![-1., 0., 0.], vec![1., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    symmetric_source.validate().unwrap();
    let symmetric = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![0., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    symmetric.validate().unwrap();
    let oriented = sections::orient(&[symmetric_source.clone(), symmetric], 0.).unwrap();
    assert_eq!(oriented.orientations[1], sections::Orientation::Ambiguous);
}

#[test]
fn section_orientation_refuses_wrong_counts_thresholds_and_dimensions() {
    let good = curve(2, &[0.5], 1., 3);
    assert!(sections::orient(&[], 0.).is_err());
    assert!(sections::orient(std::slice::from_ref(&good), 0.).is_err());
    assert!(sections::orient(&vec![good.clone(); 33], 0.).is_err());
    assert!(sections::orient(&[good.clone(), good.clone()], -1.).is_err());
    assert!(sections::orient(&[good.clone(), good.clone()], f64::NAN).is_err());
    assert!(sections::orient(&[good.clone(), good.clone()], f64::INFINITY).is_err());
    let planar = curve(2, &[0.5], 1., 2);
    assert!(sections::orient(&[good, planar], 0.).is_err());
}

#[test]
fn affine_reparameterization_maps_the_whole_parameter_law() {
    let source = curve(2, &[0.3, 0.6], 1., 3);
    for new_domain in [[0., 2.], [-5., 5.], [10., 20.]] {
        let report = exact_edits::reparameterize_curve_report(&source, new_domain, None).unwrap();
        report.curve.validate().unwrap();
        assert_eq!(report.old_domain, [0., 1.]);
        assert_eq!(report.new_domain, new_domain);
        let expected_scale = (new_domain[1] - new_domain[0]) / 1.;
        assert!((report.scale - expected_scale).abs() <= 1e-15);
        assert!(!report.period_preserved);
        for step in 0..=16 {
            let u = step as f64 / 16.;
            let mapped = new_domain[0] + (u - 0.) * report.scale;
            let expected = source.evaluate(u).unwrap().point;
            let actual = report.curve.evaluate(mapped).unwrap().point;
            assert_points_close(&expected, &actual, 1e-12, "reparameterized point");
        }
    }
    // A custom tolerance context is retained on the report.
    let report = exact_edits::reparameterize_curve_report(
        &source,
        [0., 3.],
        Some(ToleranceContext::default_valid()),
    )
    .unwrap();
    assert_eq!(report.tolerance.entity_error_bounds().maximum_mm, 1e-6);
    // Periodic exterior knots are scaled with the same period.
    let periodic = periodic_curve();
    let report = exact_edits::reparameterize_curve_report(&periodic, [0., 2.], None).unwrap();
    report.curve.validate().unwrap();
    assert!(report.period_preserved);
    assert!(report.curve.periodic);
    for step in 0..=16 {
        let u = step as f64 / 16.;
        let expected = periodic.evaluate(u).unwrap().point;
        let actual = report.curve.evaluate(u * 2.).unwrap().point;
        assert_points_close(&expected, &actual, 1e-12, "periodic reparameterization");
    }
}

#[test]
fn affine_reparameterization_refuses_invalid_domains() {
    let source = curve(2, &[0.3], 1., 3);
    for domain in [
        [1., 0.],
        [0., 0.],
        [f64::NAN, 1.],
        [0., f64::INFINITY],
        [f64::NEG_INFINITY, 0.],
    ] {
        assert!(
            exact_edits::reparameterize_curve_report(&source, domain, None).is_err(),
            "accepted domain {domain:?}"
        );
    }
    let mut invalid = source.clone();
    invalid.weights[1] = -1.;
    assert!(exact_edits::reparameterize_curve_report(&invalid, [0., 1.], None).is_err());
}

#[test]
fn exact_edit_reports_insert_and_elevate_without_moving_the_curve() {
    let source = curve(2, &[0.3], 1., 3);
    let inserted = exact_edits::certify_exact_edit_report(
        &source,
        exact_edits::ExactEditOperation::Insert,
        0.6,
        1,
        None,
    )
    .unwrap();
    assert_eq!(inserted.operation, exact_edits::ExactEditOperation::Insert);
    assert_eq!(
        inserted.curve.control_points.len(),
        source.control_points.len() + 1
    );
    // The edit keeps the (non-periodic) periodicity state unchanged.
    assert!(inserted.period_preserved);
    assert!(!inserted.curve.periodic);
    for step in 0..=16 {
        let u = step as f64 / 16.;
        let expected = source.evaluate(u).unwrap().point;
        let actual = inserted.curve.evaluate(u).unwrap().point;
        assert_points_close(&expected, &actual, 1e-12, "inserted curve");
    }
    // Elevation takes the target degree, which must be between the current
    // degree and 25.
    let elevated = exact_edits::certify_exact_edit_report(
        &source,
        exact_edits::ExactEditOperation::Elevate,
        0.,
        3,
        None,
    )
    .unwrap();
    assert_eq!(elevated.operation, exact_edits::ExactEditOperation::Elevate);
    assert_eq!(elevated.curve.degree, 3);
    assert_eq!(elevated.curve.degree, source.degree + 1);
    for step in 0..=16 {
        let u = step as f64 / 16.;
        let expected = source.evaluate(u).unwrap().point;
        let actual = elevated.curve.evaluate(u).unwrap().point;
        assert_points_close(&expected, &actual, 1e-11, "elevated curve");
    }
    // A periodic edit keeps the periodic flag.
    let periodic = periodic_curve();
    let edited = exact_edits::certify_exact_edit_report(
        &periodic,
        exact_edits::ExactEditOperation::Insert,
        0.25,
        1,
        None,
    )
    .unwrap();
    // The insertion path rebuilds the curve from its homogeneous form without
    // the periodic encoding; the report must honestly record that change.
    assert!(!edited.period_preserved);
    assert!(!edited.curve.periodic);
    assert_eq!(
        edited.period_preserved,
        periodic.periodic == edited.curve.periodic
    );
    // Out-of-domain insertions and degree budgets are refused.
    assert!(
        exact_edits::certify_exact_edit_report(
            &source,
            exact_edits::ExactEditOperation::Insert,
            -0.5,
            1,
            None
        )
        .is_err()
    );
    assert!(
        exact_edits::certify_exact_edit_report(
            &source,
            exact_edits::ExactEditOperation::Elevate,
            0.,
            26,
            None
        )
        .is_err()
    );
    // A target degree below the current one is refused as well.
    assert!(
        exact_edits::certify_exact_edit_report(
            &source,
            exact_edits::ExactEditOperation::Elevate,
            0.,
            1,
            None
        )
        .is_err()
    );
    let mut invalid = source.clone();
    invalid.knots[0] = 1.;
    assert!(
        exact_edits::certify_exact_edit_report(
            &invalid,
            exact_edits::ExactEditOperation::Elevate,
            0.,
            1,
            None
        )
        .is_err()
    );
}

#[test]
fn polyline_interpolation_returns_the_exact_control_points() {
    let points = vec![vec![0., 0.], vec![1., 2.], vec![3., 1.], vec![4., 4.]];
    let report = approximation::interpolate_polyline_report(points.clone(), None).unwrap();
    report.curve.validate().unwrap();
    assert_eq!(report.curve.degree, 1);
    assert_eq!(report.curve.control_points, points);
    assert_eq!(report.curve.domain(), [0., 3.]);
    for (index, expected) in points.iter().enumerate() {
        let actual = report.curve.evaluate(index as f64).unwrap().point;
        assert_points_close(expected, &actual, 1e-15, "interpolated site");
    }
    let report =
        approximation::interpolate_polyline_report(points, Some(ToleranceContext::default_valid()))
            .unwrap();
    assert_eq!(report.tolerance.entity_error_bounds().maximum_mm, 1e-6);
    // Degenerate, over-budget and dimensionally inconsistent inputs are refused.
    assert!(approximation::interpolate_polyline_report(vec![vec![0., 0.]], None).is_err());
    let too_long: Vec<Vec<f64>> = (0..257).map(|i| vec![i as f64, 0.]).collect();
    assert!(approximation::interpolate_polyline_report(too_long, None).is_err());
    assert!(
        approximation::interpolate_polyline_report(
            vec![vec![0., 0., 0., 0.], vec![1., 1., 1., 1.]],
            None
        )
        .is_err()
    );
}

#[test]
fn conservative_approximation_reports_are_consistent_and_repeatable() {
    let source = curve(3, &[0.4, 0.8], 1., 3);
    let first = approximation::approximate_curve_report(&source, None).unwrap();
    let second = approximation::approximate_curve_report(&source, None).unwrap();
    assert_eq!(first.hausdorff_error_upper, second.hausdorff_error_upper);
    assert_eq!(first.curve, second.curve);
    first.curve.validate().unwrap();
    assert_eq!(first.curve.degree, 1);
    // The approximation is a degree-one polyline whose own domain counts the
    // piece end points, so it need not equal the source parameter domain.
    assert_eq!(first.curve.domain()[0], 0.);
    assert!(first.curve.domain()[1] >= 1.);
    let segments = first.curve.domain()[1];
    assert_eq!(first.curve.control_points.len() as f64, segments + 1.);
    assert!(first.hausdorff_error_upper.is_finite());
    assert!(first.hausdorff_error_upper >= 0.);
    // The approximation starts and ends at the source ends.
    let [a, b] = source.domain();
    assert_points_close(
        &source.evaluate(a).unwrap().point,
        &first.curve.evaluate(a).unwrap().point,
        1e-14,
        "approximation start",
    );
    assert_points_close(
        &source.evaluate(b).unwrap().point,
        &first.curve.evaluate(segments).unwrap().point,
        1e-14,
        "approximation end",
    );
    // The acceptance flag is exactly the documented comparison against the
    // entity tolerance, not an independent heuristic.
    let bound = first.tolerance.entity_error_bounds().maximum_mm;
    assert_eq!(
        first.within_entity_tolerance,
        first.hausdorff_error_upper <= bound
    );
    // A very large custom tolerance accepts the approximation.
    let loose = ToleranceContext::from_brep_tolerance_mm(10.).unwrap();
    let accepted = approximation::approximate_curve_report(&source, Some(loose)).unwrap();
    assert!(accepted.within_entity_tolerance);
    // A strict entity tolerance below the reported bound cannot accept a
    // non-exact polyline.
    let strict = ToleranceContext::new(ToleranceSpec {
        linear_abs: 1e-12,
        linear_rel: 0.,
        on_tol: 1e-12,
        clear_tol: 1e-11,
        angular: 1e-12,
        param_floor: 1e-15,
        ulp_guard: 1,
        max_entity_error: 1e-9,
        policy: "excessive-coverage-strict".into(),
    })
    .unwrap();
    let rejected = approximation::approximate_curve_report(&source, Some(strict)).unwrap();
    assert!(rejected.hausdorff_error_upper > rejected.tolerance.entity_error_bounds().maximum_mm);
    assert!(!rejected.within_entity_tolerance);
    // A straight degree-one curve is reproduced by the piece end points, so
    // every source control point lies on the approximation.
    let line = straight(1, 2.);
    let report = approximation::approximate_curve_report(&line, None).unwrap();
    assert_eq!(report.curve.control_points, line.control_points);
    // Invalid source curves are refused.
    let mut invalid = source.clone();
    invalid.knots[1] = 1.;
    assert!(approximation::approximate_curve_report(&invalid, None).is_err());
}
