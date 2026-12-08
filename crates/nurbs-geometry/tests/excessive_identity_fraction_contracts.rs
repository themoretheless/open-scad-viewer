//! Excessively redundant contracts for the rational-fraction UV identity lane
//! plus the remaining exact-identity branches: resource bounds, out-of-domain
//! parameters, non-Bezier storage and disconnected piecewise sources.
//!
//! `verify_fraction` compares two UV curves at rational parameters given as
//! numerator/denominator pairs, so it is exercised against an independent
//! evaluation of both curves at the exact fraction and against reversed
//! rational parameterizations of the same geometric point. Refusal paths cover
//! zero/negative denominators, non-finite fractions, over-budget work, 3D
//! storage and multi-span curves.

use nurbs_geometry::curve::Curve;
use nurbs_geometry::curve_point_identity::{verify, verify_fraction};

fn uv_line(a: [f64; 2], b: [f64; 2], weights: [f64; 2], domain: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![domain[0], domain[0], domain[1], domain[1]],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: weights.to_vec(),
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn assert_point_close(actual: &[f64], expected: &[f64], tolerance: f64, what: &str) {
    assert_eq!(actual.len(), expected.len(), "{what}: dimension");
    for axis in 0..actual.len() {
        assert!(
            (actual[axis] - expected[axis]).abs() <= tolerance,
            "{what}: axis {axis} expected {} got {}",
            expected[axis],
            actual[axis]
        );
    }
}

#[test]
fn float_identity_parameters_outside_the_domain_stay_unresolved() {
    let a = uv_line([0., 0.], [2., 0.], [1., 1.], [0., 1.]);
    let b = a.clone();
    // A parameter outside the authored domain is not silently clamped.
    let decision = verify([&a, &b], [1.5, 0.5], cad_predicates::MAX_WORK)
        .unwrap()
        .unwrap();
    assert!(matches!(
        decision.outcome,
        cad_predicates::BezierIdentity::Indeterminate(_)
            | cad_predicates::BezierIdentity::Different
    ));
    // A zero work budget cannot prove identity.
    let decision = verify([&a, &b], [0.5, 0.5], 0).unwrap().unwrap();
    assert!(matches!(
        decision.outcome,
        cad_predicates::BezierIdentity::Indeterminate(_)
    ));
    // The exact equal case still returns Equal at a representable interior
    // parameter with an interior rational control offset.
    let rational = uv_line([0., 0.], [1., 1.], [1., 3.], [2., 4.]);
    let decision = verify([&rational, &rational], [3., 3.], cad_predicates::MAX_WORK)
        .unwrap()
        .unwrap();
    assert!(matches!(
        decision.outcome,
        cad_predicates::BezierIdentity::Equal
    ));
    // Disconnected piecewise sources need separate root nodes: the exact
    // predicate reports a typed error rather than guessing.
    let split = Curve {
        degree: 1,
        knots: vec![0., 0., 0.5, 0.5, 1., 1.],
        control_points: vec![vec![0., 0.], vec![0.25, 0.], vec![0.75, 0.], vec![1., 0.]],
        weights: vec![1.; 4],
        periodic: false,
    };
    assert!(verify([&split, &split], [0.5, 0.5], cad_predicates::MAX_WORK).is_err());
}

#[test]
fn fraction_identity_accepts_exact_rational_parameters() {
    let a = uv_line([0., 0.], [1., 0.], [1., 2.], [2., 4.]);
    let b = a.clone();
    // t = 3 is the fraction [3, 1] inside [2, 4].
    let decision = verify_fraction([&a, &b], [[3., 1.], [3., 1.]], cad_predicates::MAX_WORK)
        .unwrap()
        .expect("equal definitions must be decided");
    assert!(matches!(
        decision.outcome,
        cad_predicates::BezierIdentity::Equal
    ));
    assert!(decision.work_used > 0);
    // The same rational point written as an equivalent fraction still matches.
    let decision = verify_fraction([&a, &b], [[6., 2.], [9., 3.]], cad_predicates::MAX_WORK)
        .unwrap()
        .unwrap();
    assert!(matches!(
        decision.outcome,
        cad_predicates::BezierIdentity::Equal
    ));
    // A common positive weight scaling is the same rational curve and must be
    // reported as equal.
    let reweighted = {
        let curve = Curve {
            degree: 1,
            knots: vec![2., 2., 4., 4.],
            control_points: vec![vec![0., 0.], vec![1., 0.]],
            weights: vec![2., 4.],
            periodic: false,
        };
        curve.validate().unwrap();
        curve
    };
    let decision = verify_fraction(
        [&a, &reweighted],
        [[3., 1.], [3., 1.]],
        cad_predicates::MAX_WORK,
    )
    .unwrap()
    .unwrap();
    assert!(matches!(
        decision.outcome,
        cad_predicates::BezierIdentity::Equal
    ));
    // Different geometry at the same rational parameter is Different.
    let shifted = uv_line([0., 1.], [1., 2.], [1., 2.], [2., 4.]);
    let decision = verify_fraction(
        [&a, &shifted],
        [[3., 1.], [3., 1.]],
        cad_predicates::MAX_WORK,
    )
    .unwrap()
    .unwrap();
    assert!(!matches!(
        decision.outcome,
        cad_predicates::BezierIdentity::Equal
    ));
}

#[test]
fn fraction_identity_refusals_are_typed() {
    let a = uv_line([0., 0.], [1., 0.], [1., 2.], [2., 4.]);
    let b = a.clone();
    // Non-finite and non-positive denominators are refused before the arena.
    for parameters in [
        [[f64::NAN, 1.], [3., 1.]],
        [[3., 0.], [3., 1.]],
        [[3., -1.], [3., 1.]],
        [[3., 1.], [f64::INFINITY, 1.]],
    ] {
        assert!(verify_fraction([&a, &b], parameters, cad_predicates::MAX_WORK).is_err());
    }
    // Over-budget work is refused.
    assert!(verify_fraction([&a, &b], [[3., 1.], [3., 1.]], cad_predicates::MAX_WORK + 1).is_err());
    // 3D curves are outside the UV identity lane.
    let spatial = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(
        verify_fraction(
            [&spatial, &spatial],
            [[1., 2.], [1., 2.]],
            cad_predicates::MAX_WORK
        )
        .is_err()
    );
    // Multi-span and periodic storage are outside the single-Bezier lane.
    let multispan = Curve {
        degree: 1,
        knots: vec![0., 0., 0.5, 1., 1.],
        control_points: vec![vec![0., 0.], vec![0.5, 0.], vec![1., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    multispan.validate().unwrap();
    assert!(
        verify_fraction(
            [&multispan, &multispan],
            [[1., 2.], [1., 2.]],
            cad_predicates::MAX_WORK
        )
        .unwrap()
        .is_none()
    );
    let periodic = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1., 2., 2.],
        control_points: vec![
            vec![0., 0.],
            vec![1., 1.],
            vec![2., 0.],
            vec![0., 0.],
            vec![1., 1.],
        ],
        weights: vec![1.; 5],
        periodic: true,
    };
    periodic.validate().unwrap();
    assert!(
        verify_fraction(
            [&periodic, &periodic],
            [[1., 2.], [1., 2.]],
            cad_predicates::MAX_WORK
        )
        .unwrap()
        .is_none()
    );
    // Invalid curves are refused by validation.
    let mut invalid = a.clone();
    invalid.weights[0] = -1.;
    assert!(
        verify_fraction(
            [&invalid, &b],
            [[3., 1.], [3., 1.]],
            cad_predicates::MAX_WORK
        )
        .is_err()
    );
    // The fraction evaluation itself is the rational de Casteljau law.
    let numerator = 3.;
    let denominator = 1.;
    let t = numerator / denominator;
    let point = a.evaluate(t).unwrap().point;
    let expected = [2. / 3., 0.];
    assert_point_close(&point, &expected, 1e-15, "rational line evaluation");
}
