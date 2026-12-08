//! Excessively redundant contracts for the geometry helpers that were still
//! under-covered: exact UV point identity on piecewise/rational storage, the
//! bounded exact-arithmetic kernel and the geometry primitive wrappers.
//!
//! The identity checks exercise both the exact single-span path and the
//! piecewise path (knots are copied into the predicate arena); the bounded
//! arithmetic checks exact rational round-trips, representability refusals and
//! the 4096-bit resource guard; the primitive wrappers are verified against
//! their closed-form affine/weighted definitions.

use num_bigint::BigInt;
use num_rational::BigRational as Q;
use nurbs_geometry::bounded_rational::{Error, Work};
use nurbs_geometry::curve::Curve;
use nurbs_geometry::curve_point_identity::verify;
use nurbs_geometry::geometry::{
    HomogeneousPoint3, Point3, Vector3, de_casteljau, de_casteljau_homogeneous,
};

fn uv_line(controls: Vec<[f64; 2]>, knots: Vec<f64>) -> Curve {
    let curve = Curve {
        degree: 1,
        control_points: controls.iter().map(|p| p.to_vec()).collect(),
        knots,
        weights: vec![1.; controls.len()],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn assert_point_close(actual: Point3, expected: [f64; 3], tolerance: f64, what: &str) {
    let actual = actual.coordinates();
    for axis in 0..3 {
        assert!(
            (actual[axis] - expected[axis]).abs() <= tolerance,
            "{what}: axis {axis} expected {} got {}",
            expected[axis],
            actual[axis]
        );
    }
}

#[test]
fn piecewise_and_rational_uv_identity_decisions_are_sound() {
    // Two spans with an interior knot at 0.5: the piecewise arena path.
    let piecewise = uv_line(
        vec![[0., 0.], [0.5, 1.], [1., 0.]],
        vec![0., 0., 0.5, 1., 1.],
    );
    let decision = verify(
        [&piecewise, &piecewise],
        [0.25, 0.25],
        cad_predicates::MAX_WORK,
    )
    .unwrap()
    .expect("identical piecewise definitions must be decided");
    assert!(matches!(
        decision.outcome,
        cad_predicates::BezierIdentity::Equal
    ));
    // The interior knot parameter itself is still evaluable exactly.
    let decision = verify(
        [&piecewise, &piecewise],
        [0.5, 0.5],
        cad_predicates::MAX_WORK,
    )
    .unwrap()
    .unwrap();
    assert!(matches!(
        decision.outcome,
        cad_predicates::BezierIdentity::Equal
    ));
    // A single-span and a two-span definition of the same line are different
    // representations: the predicate must not claim equality.
    let single = uv_line(vec![[0., 0.], [1., 0.]], vec![0., 0., 1., 1.]);
    let decision = verify(
        [&single, &piecewise],
        [0.25, 0.25],
        cad_predicates::MAX_WORK,
    )
    .unwrap();
    if let Some(decision) = decision {
        assert!(!matches!(
            decision.outcome,
            cad_predicates::BezierIdentity::Equal
        ));
    }
    // Same rational point from two representations: never an unresolved panic,
    // and equality is only reported for the same definition.
    let rational = Curve {
        degree: 1,
        control_points: vec![vec![0., 0.], vec![2., 0.]],
        knots: vec![0., 0., 1., 1.],
        weights: vec![1., 1.],
        periodic: false,
    };
    rational.validate().unwrap();
    let elevated = rational.elevate(2).unwrap();
    let decision = verify(
        [&rational, &elevated],
        [0.25, 0.25],
        cad_predicates::MAX_WORK,
    );
    assert!(decision.is_ok());
    // Zero-degree storage is rejected by the curve contract itself.
    let constant = Curve {
        degree: 0,
        control_points: vec![vec![1., 2.]],
        knots: vec![0., 1.],
        weights: vec![1.],
        periodic: false,
    };
    assert!(constant.validate().is_err());
    assert!(verify([&constant, &constant], [0.5, 0.5], cad_predicates::MAX_WORK).is_err());
    // Invalid curves are refused by validation, not by the predicate.
    let mut invalid = rational.clone();
    invalid.weights[0] = -1.;
    assert!(verify([&invalid, &rational], [0.5, 0.5], cad_predicates::MAX_WORK).is_err());
}

#[test]
fn bounded_work_round_trips_exact_binary64_values() {
    let mut work = Work {
        used: 0,
        limit: 10_000,
    };
    let half = work.lift(0.5).unwrap();
    assert_eq!(half, Q::new(BigInt::from(1), BigInt::from(2)));
    assert_eq!(work.float(&half).unwrap(), 0.5);
    assert_eq!(workspace_float(&mut work, 0.1), 0.1);
    assert_eq!(workspace_float(&mut work, -3.25), -3.25);
    assert_eq!(workspace_float(&mut work, 1e300), 1e300);
    // A non-dyadic rational is not representable as binary64, even though its
    // nearest float is finite.
    let third = work
        .op(
            &Q::from_integer(1.into()),
            &Q::from_integer(3.into()),
            |a, b| a / b,
        )
        .unwrap();
    assert_eq!(work.float(&third), Err(Error::NotRepresentable));
    // NaN and infinities cannot be lifted.
    assert_eq!(work.lift(f64::NAN), Err(Error::NotRepresentable));
    assert_eq!(work.lift(f64::INFINITY), Err(Error::NotRepresentable));
    assert_eq!(work.lift(f64::NEG_INFINITY), Err(Error::NotRepresentable));
    // The charge ledger refuses work beyond the declared budget.
    let mut tight = Work { used: 0, limit: 1 };
    assert!(tight.lift(1.).is_ok());
    assert_eq!(tight.lift(2.), Err(Error::ResourceLimit));
    // Repeated squaring grows the numerator past the 4096-bit guard.
    let mut grow = Work {
        used: 0,
        limit: u64::MAX,
    };
    let mut value = grow.lift(3.).unwrap();
    let mut refused = false;
    for _ in 0..16 {
        match grow.op(&value, &value, |a, b| a * b) {
            Ok(next) => value = next,
            Err(error) => {
                assert_eq!(error, Error::ResourceLimit);
                refused = true;
                break;
            }
        }
    }
    assert!(
        refused,
        "the 4096-bit guard must refuse astronomically large numerators"
    );
}

fn workspace_float(work: &mut Work, value: f64) -> f64 {
    let rational = work.lift(value).unwrap();
    work.float(&rational).unwrap()
}

#[test]
fn bounded_integer_operations_charge_and_guard_bits() {
    let mut work = Work {
        used: 0,
        limit: 10_000,
    };
    let sum = work
        .int(&BigInt::from(10), &BigInt::from(20), |a, b| a + b)
        .unwrap();
    assert_eq!(sum, BigInt::from(30));
    let product = work
        .int(&BigInt::from(7), &BigInt::from(6), |a, b| a * b)
        .unwrap();
    assert_eq!(product, BigInt::from(42));
    // A tiny budget refuses before executing the operation.
    let mut tight = Work { used: 0, limit: 0 };
    assert_eq!(
        tight.int(&BigInt::from(1), &BigInt::from(1), |a, b| a + b),
        Err(Error::ResourceLimit)
    );
    // A result above 4096 bits is refused by the bit guard.
    let huge = BigInt::from(1) << 5000u32;
    assert_eq!(
        work.int(&huge, &BigInt::from(1), |a, b| a + b),
        Err(Error::ResourceLimit)
    );
    // Zero-width results stay representable.
    assert_eq!(
        work.int(&huge, &huge, |a, b| a - b).unwrap(),
        BigInt::from(0)
    );
}

#[test]
fn geometry_primitives_follow_their_affine_laws() {
    let point = Point3::new([1., 2., 3.]).unwrap();
    assert_eq!(point.coordinates(), [1., 2., 3.]);
    assert_eq!(
        Point3::try_from_slice(&[1., 2., 3.]).unwrap().coordinates(),
        [1., 2., 3.]
    );
    assert!(Point3::try_from_slice(&[1., 2.]).is_err());
    assert!(Point3::new([f64::NAN, 0., 0.]).is_err());
    let translated = point.translated(Vector3::new([1., -1., 0.5]).unwrap());
    assert_eq!(translated.coordinates(), [2., 1., 3.5]);
    // Weighted points scale in homogeneous coordinates.
    let weighted = point.weighted(2.).unwrap();
    assert_eq!(weighted.coordinates(), [2., 4., 6., 2.]);
    assert_point_close(
        weighted.project().unwrap(),
        [1., 2., 3.],
        1e-15,
        "projection",
    );
    assert!(point.weighted(0.).is_err());
    assert!(point.weighted(f64::NAN).is_err());
    assert!(point.weighted(-1.).is_err());
    // Explicit homogeneous construction and interpolation.
    let first = HomogeneousPoint3::from_weighted(Point3::new([0., 0., 0.]).unwrap(), 1.).unwrap();
    let second = HomogeneousPoint3::from_weighted(Point3::new([2., 4., 0.]).unwrap(), 2.).unwrap();
    let middle = first.lerp(second, 0.5);
    // Homogeneous interpolation is linear in (w·x, w), not in Euclidean points.
    assert_eq!(middle.coordinates(), [2., 4., 0., 1.5]);
    assert_point_close(
        middle.project().unwrap(),
        [4. / 3., 8. / 3., 0.],
        1e-15,
        "lerp projection",
    );
    // Vector algebra is the Euclidean dot/norm law.
    let a = Vector3::new([1., 2., 2.]).unwrap();
    let b = Vector3::new([2., -1., 0.]).unwrap();
    assert_eq!(a.dot(b), 0.);
    assert_eq!(a.norm(), 3.);
    assert!(Vector3::new([f64::INFINITY, 0., 0.]).is_err());
}

#[test]
fn de_casteljau_matches_bernstein_and_homogeneous_quotients() {
    let controls = [
        Point3::new([0., 0., 0.]).unwrap(),
        Point3::new([1., 2., 0.]).unwrap(),
        Point3::new([2., 0., 0.]).unwrap(),
    ];
    assert_point_close(
        de_casteljau(&controls, 0.).unwrap(),
        [0., 0., 0.],
        1e-15,
        "left end",
    );
    assert_point_close(
        de_casteljau(&controls, 1.).unwrap(),
        [2., 0., 0.],
        1e-15,
        "right end",
    );
    assert_point_close(
        de_casteljau(&controls, 0.5).unwrap(),
        [1., 1., 0.],
        1e-15,
        "quadratic midpoint",
    );
    for t in [0.1, 0.37, 0.82] {
        let value = de_casteljau(&controls, t).unwrap().coordinates();
        let expected = [
            (1. - t) * (1. - t) * 0. + 2. * (1. - t) * t * 1. + t * t * 2.,
            (1. - t) * (1. - t) * 0. + 2. * (1. - t) * t * 2. + t * t * 0.,
            0.,
        ];
        for axis in 0..3 {
            assert!((value[axis] - expected[axis]).abs() <= 1e-14);
        }
    }
    assert!(de_casteljau(&controls, f64::NAN).is_err());
    assert!(de_casteljau(&[], 0.5).is_err());
    // The homogeneous version must divide by the interpolated weight.
    let homogeneous = [
        HomogeneousPoint3::from_weighted(Point3::new([0., 0., 0.]).unwrap(), 1.).unwrap(),
        HomogeneousPoint3::from_weighted(Point3::new([1., 2., 0.]).unwrap(), 2.).unwrap(),
        HomogeneousPoint3::from_weighted(Point3::new([2., 0., 0.]).unwrap(), 1.).unwrap(),
    ];
    assert_point_close(
        de_casteljau_homogeneous(&homogeneous, 0.5).unwrap(),
        [1., 4. / 3., 0.],
        1e-15,
        "homogeneous midpoint",
    );
    assert!(de_casteljau_homogeneous(&homogeneous, f64::NAN).is_err());
    // A zero weight at an endpoint is refused instead of dividing by zero.
    let bad = [
        HomogeneousPoint3 {
            weighted: Point3([1., 0., 0.]),
            weight: 0.,
        },
        HomogeneousPoint3 {
            weighted: Point3([2., 0., 0.]),
            weight: 1.,
        },
    ];
    assert!(de_casteljau_homogeneous(&bad, 0.).is_err());
}
