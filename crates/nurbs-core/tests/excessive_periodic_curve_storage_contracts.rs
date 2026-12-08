//! Excessively redundant contracts for exact periodic curve storage: opening,
//! seam rotation/insertion, restrictions and clamped storage on the original
//! clock.

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::exact_curve_merge::{
    clamp_exact_curve, clamp_exact_curve_on, insert_and_rotate_periodic_curve_seam,
    open_exact_periodic_curve, restrict_exact_periodic_curve,
    restrict_exact_periodic_curve_over_turns, rotate_periodic_curve_at_exact_knot,
};

const WORK: u64 = 1_000_000;

fn periodic_ring() -> Curve {
    let ring = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let curve = Curve {
        degree: 1,
        knots: vec![-1., 0., 1., 2., 3., 4., 5.],
        control_points: ring.iter().map(|xy| xy.to_vec()).collect(),
        weights: vec![1.; 5],
        periodic: true,
    };
    curve.validate().unwrap();
    curve
}

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn opening_rotating_and_inserting_periodic_seams() {
    let ring = periodic_ring();
    // Opening produces the nonperiodic curve over the same one-period window.
    let opened = open_exact_periodic_curve(&ring, WORK).unwrap();
    let opened_curve = opened.curve.expect("opened periodic curve");
    opened_curve.validate().unwrap();
    assert!(!opened_curve.periodic);
    let domain = opened_curve.domain();
    assert!((domain[1] - domain[0] - 4.).abs() <= 1e-12);
    // Rotating onto an authored knot keeps the period on the new window.
    let rotated = rotate_periodic_curve_at_exact_knot(&ring, 2., WORK).unwrap();
    let rotated_curve = rotated.curve.expect("rotated periodic curve");
    rotated_curve.validate().unwrap();
    assert!(rotated_curve.periodic);
    let domain = rotated_curve.domain();
    assert!((domain[0] - 2.).abs() <= 1e-12);
    assert!((domain[1] - 6.).abs() <= 1e-12);
    // Rotating to a non-knot cannot be exact.
    let refused = rotate_periodic_curve_at_exact_knot(&ring, 2.5, WORK).unwrap();
    assert!(refused.curve.is_none());
    assert!(refused.refusal.is_some());
    // Inserting a seam inside a span adds a control and keeps periodicity.
    let inserted = insert_and_rotate_periodic_curve_seam(&ring, 2.5, WORK).unwrap();
    let inserted_curve = inserted.curve.expect("seam-inserted curve");
    inserted_curve.validate().unwrap();
    assert!(inserted_curve.control_points.len() > ring.control_points.len());
    assert!(inserted_curve.periodic);
    let domain = inserted_curve.domain();
    assert!((domain[0] - 2.5).abs() <= 1e-12);
    assert!((domain[1] - 6.5).abs() <= 1e-12);
    // A rotation parameter outside the half-open source window is refused.
    match rotate_periodic_curve_at_exact_knot(&ring, 6.5, WORK) {
        Ok(report) => {
            assert!(report.curve.is_none());
            assert!(report.refusal.is_some());
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    assert!(insert_and_rotate_periodic_curve_seam(&ring, 2.5, 0).is_err());
}

#[test]
fn restrictions_and_clamped_storage() {
    let ring = periodic_ring();
    // Partial restriction retains one clamped segment.
    let part = restrict_exact_periodic_curve(&ring, [0.5, 1.5], WORK).unwrap();
    let part = part.curve.expect("restricted periodic curve");
    part.validate().unwrap();
    assert!(!part.periodic);
    // Multi-turn restriction keeps the original linear clock across periods.
    let turns = restrict_exact_periodic_curve_over_turns(&ring, [0.5, 4.5], WORK).unwrap();
    let turns = turns.curve.expect("multi-turn restricted curve");
    turns.validate().unwrap();
    let domain = turns.domain();
    assert!((domain[1] - domain[0] - 4.).abs() <= 1e-9);
    // Clamped storage keeps an open curve over its full window.
    let open = line2([0., 0.], [2., 0.]);
    let clamped = clamp_exact_curve(&open, WORK).unwrap();
    let clamped = clamped.curve.expect("clamped curve");
    clamped.validate().unwrap();
    assert!(!clamped.periodic);
    let on = clamp_exact_curve_on(&open, [0.2, 0.8], WORK).unwrap();
    let on = on.curve.expect("clamped restriction");
    on.validate().unwrap();
    let domain = on.domain();
    assert!((domain[0] - 0.2).abs() <= 1e-12);
    assert!((domain[1] - 0.8).abs() <= 1e-12);
    // Invalid windows and work budgets are typed errors.
    assert!(restrict_exact_periodic_curve(&ring, [2., 1.], WORK).is_err());
    assert!(restrict_exact_periodic_curve(&ring, [0.5, 1.5], 0).is_err());
    assert!(clamp_exact_curve(&open, 0).is_err());
}
