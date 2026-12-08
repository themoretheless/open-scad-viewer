//! Excessively redundant contracts for swept-ball capsule/box clearance
//! partitions along a toolpath.
//!
//! A line one unit above a capsule/box with tool radius 0.1 has the exact
//! signed gap 1 - r_obstacle - 0.1; partitions must publish matching cell gap
//! bounds and a status from the directional family, while invalid requests are
//! typed refusals.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    BoxObstacle, CapsuleObstacle, DirectionalMotionStatus, partition_curve_box_clearance,
    partition_curve_capsule_clearance,
};

const WORK: usize = 100_000;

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
fn capsule_and_box_partitions_publish_signed_gaps() {
    let curve = line3([0., 1., 0.], [1., 1., 0.]);
    // Capsule along X with radius 0.2: gap = 1 - 0.2 - 0.1 = 0.7.
    let capsule = CapsuleObstacle {
        endpoints: [&[0., 0., 0.], &[1., 0., 0.]],
        radius: 0.2,
    };
    let partition =
        partition_curve_capsule_clearance(&curve, [0., 1.], &[capsule], 0.1, 1e-3, WORK).unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.work_obstacle_cells > 0);
    for cell in &partition.cells {
        assert_eq!(cell.gap_bounds.len(), 1);
        assert_contains(cell.gap_bounds[0], 0.7, 1e-3, "capsule cell gap");
        assert!(matches!(
            cell.status,
            DirectionalMotionStatus::Within
                | DirectionalMotionStatus::Exceeds
                | DirectionalMotionStatus::Undetermined
        ));
        assert!(cell.parameter_interval[0] <= cell.parameter_interval[1]);
    }
    // Box below the line: gap = 1 - 0.1 = 0.9.
    let obstacle = BoxObstacle {
        minimum: &[0., -1., 0.],
        maximum: &[1., 0., 0.],
    };
    let partition =
        partition_curve_box_clearance(&curve, [0., 1.], &[obstacle], 0.1, 1e-3, WORK).unwrap();
    assert!(!partition.cells.is_empty());
    for cell in &partition.cells {
        assert_contains(cell.gap_bounds[0], 0.9, 1e-3, "box cell gap");
    }
    // A penetrating tool closes every gap to nonpositive values.
    let partition =
        partition_curve_box_clearance(&curve, [0., 1.], &[obstacle], 3., 1e-3, WORK).unwrap();
    for cell in &partition.cells {
        let gap = cell.gap_bounds[0];
        assert!(gap[1] <= 1e-9, "penetrating gap {gap:?}");
        assert_ne!(cell.status, DirectionalMotionStatus::Within);
    }
    // Refusals: empty obstacles, negative radius, bad tolerance/budget.
    assert!(partition_curve_capsule_clearance(&curve, [0., 1.], &[], 0.1, 1e-3, WORK).is_err());
    assert!(
        partition_curve_capsule_clearance(&curve, [0., 1.], &[capsule], -1., 1e-3, WORK).is_err()
    );
    assert!(
        partition_curve_capsule_clearance(&curve, [0., 1.], &[capsule], 0.1, 0., WORK).is_err()
    );
    assert!(partition_curve_capsule_clearance(&curve, [0., 1.], &[capsule], 0.1, 1e-3, 0).is_err());
}
