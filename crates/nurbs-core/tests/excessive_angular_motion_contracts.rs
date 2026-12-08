//! Excessively redundant contracts for planar orientation-sector and angular
//! derivative limit partitions along direction curves.
//!
//! A constant direction inside/outside a first-quadrant sector fixes the
//! cardinal-axis fast path; a rotating direction curve with very large limits
//! must stay within and with tiny limits must exceed everywhere.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    DirectionalMotionStatus, partition_planar_angular_acceleration_limit,
    partition_planar_angular_speed_limit, partition_planar_orientation_sector,
};

const WORK: usize = 100_000;

fn constant2(direction: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![direction.to_vec(), direction.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn rotating() -> Curve {
    // Direction rotates from +X toward +Y: angle grows with the parameter.
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![1., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn orientation_sector_partition_uses_cardinal_fast_path() {
    let rays = [[1., 0.], [0., 1.]];
    // +X lies on the sector's first boundary: within the closed sector.
    let inside = constant2([1., 0.]);
    let partition =
        partition_planar_orientation_sector(&inside, [0., 1.], rays, 1e-9, WORK).unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.work_cells > 0);
    for cell in &partition.cells {
        assert_eq!(cell.status, DirectionalMotionStatus::Within);
    }
    // -Y is strictly outside the first quadrant.
    let outside = constant2([0., -1.]);
    let partition =
        partition_planar_orientation_sector(&outside, [0., 1.], rays, 1e-9, WORK).unwrap();
    for cell in &partition.cells {
        assert_eq!(cell.status, DirectionalMotionStatus::Exceeds);
    }
    // Coincident rays are ambiguous and rejected.
    let degenerate = [[1., 0.], [1., 0.]];
    assert!(
        partition_planar_orientation_sector(&inside, [0., 1.], degenerate, 1e-9, WORK).is_err()
    );
    // Non-planar direction curves are rejected.
    let spatial = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![1., 0., 0.], vec![1., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(partition_planar_orientation_sector(&spatial, [0., 1.], rays, 1e-9, WORK).is_err());
}

#[test]
fn angular_derivative_limits_partition_the_rotating_direction() {
    let direction = rotating();
    // A huge speed limit admits every cell.
    let within =
        partition_planar_angular_speed_limit(&direction, [0., 1.], 1e6, 1e-9, WORK).unwrap();
    assert!(!within.cells.is_empty());
    assert!(within.work_cells > 0);
    for cell in &within.cells {
        assert_eq!(cell.status, DirectionalMotionStatus::Within);
    }
    // A tiny limit exceeds in every certified cell.
    let exceeds =
        partition_planar_angular_speed_limit(&direction, [0., 1.], 1e-9, 1e-9, WORK).unwrap();
    for cell in &exceeds.cells {
        assert_eq!(cell.status, DirectionalMotionStatus::Exceeds);
    }
    // Acceleration partition shares the same cell contract.
    let acceleration =
        partition_planar_angular_acceleration_limit(&direction, [0., 1.], 1e6, 1e-9, WORK).unwrap();
    assert!(!acceleration.cells.is_empty());
    // Refusals: non-positive limits, zero budgets.
    assert!(partition_planar_angular_speed_limit(&direction, [0., 1.], -1., 1e-9, WORK).is_err());
    assert!(partition_planar_angular_speed_limit(&direction, [0., 1.], 1., 0., WORK).is_err());
    assert!(partition_planar_angular_speed_limit(&direction, [0., 1.], 1., 1e-9, 0).is_err());
}
