//! Excessively redundant contracts for windowed directional travel, speed
//! limits and position-range partitions along an original parameter window.
//!
//! The backtrack polyline (+1 then -1 along X) has exact forward/reverse
//! travel on every sub-window; the axial speed magnitude is one, and the
//! signed X projection covers [0,1] monotonically.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    DirectionalMotionStatus, directional_travel_on_interval, directional_travel_on_intervals,
    partition_directional_position_range, partition_directional_speed_limit,
};

const WORK: usize = 10_000;

fn backtrack() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 2.],
        control_points: vec![vec![0., 0.], vec![1., 0.], vec![0., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn assert_contains(bounds: [f64; 2], expected: f64, tolerance: f64, what: &str) {
    assert!(
        bounds[0] <= expected + tolerance && expected - tolerance <= bounds[1],
        "{what}: {expected} not in {bounds:?}"
    );
}

#[test]
fn windowed_travel_matches_the_backtrack() {
    let curve = backtrack();
    let report =
        directional_travel_on_interval(&curve, [0.25, 1.75], &[1., 0.], 1e-9, WORK).unwrap();
    assert_contains(report.forward_bounds, 0.75, 1e-9, "window forward");
    assert_contains(report.reverse_bounds, 0.75, 1e-9, "window reverse");
    assert_contains(report.signed_travel_bounds, 0., 1e-9, "window signed");
    assert_contains(report.total.bounds, 1.5, 1e-9, "window total");
    // Batch windows keep independent reports.
    let reports =
        directional_travel_on_intervals(&curve, &[[0., 1.], [1., 2.]], &[1., 0.], 1e-9, WORK)
            .unwrap();
    assert_eq!(reports.len(), 2);
    assert_contains(reports[0].forward_bounds, 1., 1e-9, "first forward");
    assert_contains(reports[0].reverse_bounds, 0., 1e-9, "first reverse");
    assert_contains(reports[1].forward_bounds, 0., 1e-9, "second forward");
    assert_contains(reports[1].reverse_bounds, 1., 1e-9, "second reverse");
    // Refusals: intervals outside the domain, empty batches, tiny budgets.
    assert!(directional_travel_on_interval(&curve, [0., 3.], &[1., 0.], 1e-9, WORK).is_err());
    assert!(directional_travel_on_intervals(&curve, &[], &[1., 0.], 1e-9, WORK).is_err());
    assert!(directional_travel_on_intervals(&curve, &[[0., 1.]], &[1., 0.], 1e-9, 0).is_err());
}

#[test]
fn speed_and_position_partitions_use_the_window() {
    let curve = backtrack();
    // Axial speed is exactly one on both spans.
    let within =
        partition_directional_speed_limit(&curve, [0., 2.], &[1., 0.], 2., 1e-6, WORK).unwrap();
    assert!(!within.cells.is_empty());
    assert!(within.work_cells > 0);
    for cell in &within.cells {
        assert_ne!(cell.status, DirectionalMotionStatus::Exceeds);
    }
    let exceeds =
        partition_directional_speed_limit(&curve, [0., 2.], &[1., 0.], 0.5, 1e-6, WORK).unwrap();
    for cell in &exceeds.cells {
        assert_ne!(cell.status, DirectionalMotionStatus::Within);
    }
    // X projection rises from 0 to 1; the allowed [0, 0.6] range splits it.
    let partition =
        partition_directional_position_range(&curve, [0., 1.], &[1., 0.], [0., 0.6], 1e-6, WORK)
            .unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.work_cells > 0);
    for cell in &partition.cells {
        let position = cell.position_bounds;
        assert!(position[0] <= position[1]);
        if position[1] < 0.6 {
            assert_ne!(cell.status, DirectionalMotionStatus::Exceeds);
        }
        if position[0] > 0.6 {
            assert_ne!(cell.status, DirectionalMotionStatus::Within);
        }
    }
    // The full range admits the whole window.
    let partition =
        partition_directional_position_range(&curve, [0., 1.], &[1., 0.], [0., 2.], 1e-6, WORK)
            .unwrap();
    for cell in &partition.cells {
        // Boundaries may round into an unresolved cell, never into Exceeds.
        assert_ne!(cell.status, DirectionalMotionStatus::Exceeds);
    }
    // Refusals: descending ranges and invalid budgets.
    assert!(
        partition_directional_position_range(&curve, [0., 1.], &[1., 0.], [1., 0.], 1e-6, WORK)
            .is_err()
    );
    assert!(
        partition_directional_position_range(&curve, [0., 1.], &[1., 0.], [0., 1.], 0., WORK)
            .is_err()
    );
}
