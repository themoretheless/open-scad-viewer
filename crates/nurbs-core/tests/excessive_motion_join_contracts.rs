//! Excessively redundant contracts for interior-knot turn classification and
//! two-window motion join turns.
//!
//! The right-angle polyline has a unit-speed 90-degree turn (cosine zero) at
//! its interior knot; joining a +X window to a +Y window has zero position gap
//! and the same 90-degree turn.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    DirectionalMotionStatus, classify_motion_join_turn, classify_motion_knot_turns,
};

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn corner() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 2.],
        control_points: vec![vec![0., 0.], vec![1., 0.], vec![1., 1.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn interior_knot_turns_use_the_one_sided_tangents() {
    let curve = corner();
    // 90-degree turn: cosine zero. A positive threshold exceeds, a negative
    // threshold is within.
    let strict = classify_motion_knot_turns(&curve, [0., 2.], 0.1, 100).unwrap();
    assert_eq!(strict.len(), 1);
    assert!((strict[0].parameter - 1.).abs() <= 1e-12);
    let bounds = strict[0].cosine_bounds.expect("cosine bounds");
    assert!(-1. <= bounds[0] && bounds[1] <= 1.);
    assert!(bounds[0] <= 1e-9 && bounds[1] >= -1e-9, "{bounds:?}");
    assert_eq!(strict[0].status, DirectionalMotionStatus::Exceeds);
    let relaxed = classify_motion_knot_turns(&curve, [0., 2.], -0.1, 100).unwrap();
    assert_eq!(relaxed[0].status, DirectionalMotionStatus::Within);
    // A straight line has no interior knot.
    let straight = line2([0., 0.], [1., 0.]);
    assert!(
        classify_motion_knot_turns(&straight, [0., 1.], 0., 100)
            .unwrap()
            .is_empty()
    );
    // Refusals: out-of-range cosine, window outside the domain, zero budget.
    assert!(classify_motion_knot_turns(&curve, [0., 2.], 2., 100).is_err());
    assert!(classify_motion_knot_turns(&curve, [0., 3.], 0., 100).is_err());
    assert!(classify_motion_knot_turns(&curve, [0., 2.], 0., 0).is_err());
}

#[test]
fn join_turns_combine_gap_and_turn_status() {
    let first = line2([0., 0.], [1., 0.]);
    let second = line2([1., 0.], [1., 1.]);
    let join = classify_motion_join_turn((&first, [0., 1.]), (&second, [0., 1.]), 0.1).unwrap();
    assert!(join.position_gap_bounds[0] <= join.position_gap_bounds[1]);
    let gap = join.position_gap_bounds;
    assert!(gap[0] <= 1e-9 && gap[1] >= -1e-9);
    let cosine = join.cosine_bounds.expect("join cosine bounds");
    assert!(cosine[0] <= 1e-9 && cosine[1] >= -1e-9);
    assert_eq!(join.turn_status, DirectionalMotionStatus::Exceeds);
    let relaxed = classify_motion_join_turn((&first, [0., 1.]), (&second, [0., 1.]), -0.1).unwrap();
    assert_eq!(relaxed.turn_status, DirectionalMotionStatus::Within);
    // A detached second window publishes a positive position gap.
    let detached = line2([2., 0.], [2., 1.]);
    let join = classify_motion_join_turn((&first, [0., 1.]), (&detached, [0., 1.]), 0.1).unwrap();
    assert!(join.position_gap_bounds[0] >= 0.9);
    // Refusals: invalid cosine thresholds and windows.
    assert!(classify_motion_join_turn((&first, [0., 1.]), (&second, [0., 1.]), 2.).is_err());
    assert!(classify_motion_join_turn((&first, [0., 2.]), (&second, [0., 1.]), 0.1).is_err());
}
