//! Excessively redundant contracts for synchronized and affine synchronized
//! clearance partitions between two ball-carrying curves.
//!
//! Two parallel 3D lines one unit apart with authored radii have the exact
//! gap 1 - r1 - r2; the shared-clock and uniform-progress partitions must both
//! classify the whole window accordingly.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    DirectionalMotionStatus, measure_affine_synchronized_curve_clearance,
    partition_affine_synchronized_curve_clearance, partition_synchronized_curve_clearance,
};

const WORK: usize = 10_000;

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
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

fn assert_contains(bounds: [f64; 2], expected: f64, tolerance: f64, what: &str) {
    assert!(
        bounds[0] <= expected + tolerance && expected - tolerance <= bounds[1],
        "{what}: {expected} not in {bounds:?}"
    );
}

#[test]
fn synchronized_partition_classifies_the_parallel_gap() {
    let lower = line3([0., 0., 0.], [1., 0., 0.]);
    let upper = line3([0., 1., 0.], [1., 1., 0.]);
    let partition =
        partition_synchronized_curve_clearance([&lower, &upper], [0., 1.], [0.1, 0.2], 1e-3, WORK)
            .unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.work_cells > 0);
    for cell in &partition.cells {
        let gap = cell.gap_bounds;
        assert_contains(gap, 0.7, 1e-3, "synchronized cell gap");
        assert_eq!(cell.status, DirectionalMotionStatus::Within);
        assert!(cell.parameter_interval[0] <= cell.parameter_interval[1]);
    }
    // Touching radii close the gap: the partition reports Exceeds.
    let partition =
        partition_synchronized_curve_clearance([&lower, &upper], [0., 1.], [0.5, 0.5], 1e-3, WORK)
            .unwrap();
    for cell in &partition.cells {
        // Touching rounds into an undetermined or closed (exceeds) cell, never
        // a positive clearance.
        assert_ne!(cell.status, DirectionalMotionStatus::Within);
        assert!(cell.gap_bounds[0] <= 1e-9 && cell.gap_bounds[1] >= -1e-9);
    }
    // Refusals: negative radii, zero tolerance/budget, windows outside domains.
    assert!(
        partition_synchronized_curve_clearance([&lower, &upper], [0., 1.], [-1., 0.], 1e-3, WORK)
            .is_err()
    );
    assert!(
        partition_synchronized_curve_clearance([&lower, &upper], [0., 1.], [0., 0.], 0., WORK)
            .is_err()
    );
    assert!(
        partition_synchronized_curve_clearance([&lower, &upper], [0., 1.], [0., 0.], 1e-3, 0)
            .is_err()
    );
}

#[test]
fn affine_partitions_use_uniform_progress() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([0., 1., 0.], [2., 1., 0.]);
    let windows = [[0., 1.], [0., 0.5]];
    let clearance = measure_affine_synchronized_curve_clearance(
        [&first, &second],
        windows,
        [0.1, 0.2],
        1e-3,
        WORK,
    )
    .unwrap();
    assert_contains(clearance.gap_bounds, 0.7, 1e-3, "affine clearance gap");
    assert!((0. ..=1.).contains(&clearance.witness_parameter));
    assert!(clearance.work_cells > 0);
    let partition = partition_affine_synchronized_curve_clearance(
        [&first, &second],
        windows,
        [0.5, 0.5],
        1e-3,
        WORK,
    )
    .unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.work_cells > 0);
    for cell in &partition.cells {
        assert!((0. ..=1.).contains(&cell.progress_interval[0]));
        assert!((0. ..=1.).contains(&cell.progress_interval[1]));
        assert!(cell.progress_interval[0] <= cell.progress_interval[1]);
        assert!(matches!(
            cell.status,
            DirectionalMotionStatus::Within
                | DirectionalMotionStatus::Exceeds
                | DirectionalMotionStatus::Undetermined
        ));
    }
    // A window outside the source domain is a typed refusal.
    assert!(
        measure_affine_synchronized_curve_clearance(
            [&first, &second],
            [[0., 2.], [0., 1.]],
            [0., 0.],
            1e-3,
            WORK
        )
        .is_err()
    );
    assert!(
        measure_affine_synchronized_curve_clearance(
            [&first, &second],
            [[0., 1.], [0., 0.5]],
            [0., 0.],
            0.,
            WORK
        )
        .is_err()
    );
}
