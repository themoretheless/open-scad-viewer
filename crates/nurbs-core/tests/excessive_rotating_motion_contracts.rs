//! Excessively redundant contracts for rotating planar hull obstacle
//! partitions and directional/timed knot-jump classifications.
//!
//! A constant pose with a distant half-space plane and a single-vertex hull
//! must expose non-empty clearance cells; a polyline with a direction reversal
//! at its interior knot has a closed-form axial speed jump of -1.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    DirectionalMotionLimits, DirectionalMotionStatus, TimedMotionSegment, WorkspaceHalfSpace,
    classify_directional_motion_knot_jumps, classify_timed_motion_knot_jumps,
    partition_planar_rotating_hull_obstacle_clearance,
};

const WORK: usize = 100_000;

fn constant2(point: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![point.to_vec(), point.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn corner_polyline() -> Curve {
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

fn limits(speed: f64, acceleration: f64, jerk: f64) -> DirectionalMotionLimits {
    DirectionalMotionLimits {
        speed,
        acceleration,
        jerk,
    }
}

#[test]
fn rotating_hull_partition_publishes_cells_and_work() {
    let position = constant2([0., 0.]);
    let direction = constant2([1., 0.]);
    let planes = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: 2.,
    }];
    let obstacles: [&[WorkspaceHalfSpace]; 1] = [&planes];
    let vertex = [0., 0.];
    let vertices: [&[f64]; 1] = [&vertex];
    let partition = partition_planar_rotating_hull_obstacle_clearance(
        &position,
        &direction,
        [0., 1.],
        &obstacles,
        &vertices,
        1e-6,
        WORK,
    )
    .unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.work_plane_cells > 0);
    for cell in &partition.cells {
        assert_eq!(cell.obstacles.len(), 1);
        assert!(matches!(
            cell.status,
            DirectionalMotionStatus::Within
                | DirectionalMotionStatus::Exceeds
                | DirectionalMotionStatus::Undetermined
        ));
        assert!(cell.parameter_interval[0] <= cell.parameter_interval[1]);
    }
    // Zero budget is refused.
    assert!(
        partition_planar_rotating_hull_obstacle_clearance(
            &position,
            &direction,
            [0., 1.],
            &obstacles,
            &vertices,
            1e-6,
            0,
        )
        .is_err()
    );
}

#[test]
fn knot_jumps_capture_the_direction_reversal() {
    let curve = corner_polyline();
    // Axial speed drops from 1 to 0 at the interior knot: jump -1.
    let jumps = classify_directional_motion_knot_jumps(
        &curve,
        [0., 2.],
        &[1., 0.],
        limits(0.5, 1e9, 1e9),
        100,
    )
    .unwrap();
    assert_eq!(jumps.len(), 1);
    let jump = &jumps[0];
    assert!((jump.parameter - 1.).abs() <= 1e-12);
    assert!(jump.jump_bounds[0][0] <= -1. + 1e-9 && jump.jump_bounds[0][1] >= -1. - 1e-9);
    assert_eq!(jump.statuses[0], DirectionalMotionStatus::Exceeds);
    // Very large limits admit the same jump.
    let jumps = classify_directional_motion_knot_jumps(
        &curve,
        [0., 2.],
        &[1., 0.],
        limits(1e9, 1e9, 1e9),
        100,
    )
    .unwrap();
    assert_eq!(jumps[0].statuses[0], DirectionalMotionStatus::Within);
    // Timed segment: the uniform-clock jump keeps the authored knot coordinate.
    let segment = TimedMotionSegment {
        curve: &curve,
        interval: [0., 2.],
        duration: 2.,
    };
    let jumps =
        classify_timed_motion_knot_jumps(segment, &[1., 0.], limits(0.5, 1e9, 1e9), 100).unwrap();
    assert_eq!(jumps.len(), 1);
    assert!((jumps[0].parameter - 1.).abs() <= 1e-12);
    assert_eq!(jumps[0].statuses[0], DirectionalMotionStatus::Exceeds);
    // Refusals: zero duration, zero knot budget.
    assert!(
        classify_timed_motion_knot_jumps(
            TimedMotionSegment {
                curve: &curve,
                interval: [0., 2.],
                duration: 0.,
            },
            &[1., 0.],
            limits(1., 1., 1.),
            100
        )
        .is_err()
    );
    assert!(
        classify_directional_motion_knot_jumps(&curve, [0., 2.], &[1., 0.], limits(1., 1., 1.), 0)
            .is_err()
    );
}
