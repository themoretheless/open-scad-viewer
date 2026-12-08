//! Excessively redundant contracts for scheduled curve/tool clearance:
//! overlapping traversal windows, hold phases, minimum-gap witnesses and
//! non-overlap None results.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    DirectionalMotionStatus, ScheduledTool, TimedMotionSegment,
    measure_scheduled_clearance_with_holds, measure_scheduled_curve_clearance,
    measure_scheduled_tools_clearance, partition_scheduled_clearance_with_holds,
    partition_scheduled_curve_clearance,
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

fn segment<'a>(curve: &'a Curve) -> TimedMotionSegment<'a> {
    TimedMotionSegment {
        curve,
        interval: [0., 1.],
        duration: 1.,
    }
}

#[test]
fn scheduled_clearance_witnesses_and_holds() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([0., 2., 0.], [1., 2., 0.]);
    let tools = [
        ScheduledTool {
            segment: segment(&first),
            start_time: 0.,
            radius: 0.1,
        },
        ScheduledTool {
            segment: segment(&second),
            start_time: 0.,
            radius: 0.1,
        },
    ];
    // Clear pair: minimum gap 2 - 0.2 = 1.8.
    let report = measure_scheduled_tools_clearance(&tools, 1e-2, WORK).unwrap();
    assert!(
        report.minimum.gap_bounds[0] <= 1.8 + 2e-2 && report.minimum.gap_bounds[1] >= 1.8 - 2e-2
    );
    assert_eq!(report.witness_tools, [0, 1]);
    assert!(report.minimum.work_cells > 0);
    let time = report.minimum.witness_time_bounds;
    assert!(time[0] <= time[1]);
    assert!((0. ..=1.).contains(&time[0]));
    // Overlapping pair: signed gap near -0.1 with the same witness pair.
    let overlapping = line3([0., 0.1, 0.], [1., 0.1, 0.]);
    let close = [
        ScheduledTool {
            segment: segment(&first),
            start_time: 0.,
            radius: 0.1,
        },
        ScheduledTool {
            segment: segment(&overlapping),
            start_time: 0.,
            radius: 0.1,
        },
    ];
    let report = measure_scheduled_tools_clearance(&close, 1e-2, WORK).unwrap();
    assert!(
        report.minimum.gap_bounds[0] <= 0.05,
        "{:?}",
        report.minimum.gap_bounds
    );
    // Curve overlap and holds.
    let overlap = measure_scheduled_curve_clearance(
        [segment(&first), segment(&second)],
        [0., 0.],
        [0.1, 0.1],
        1e-2,
        WORK,
    )
    .unwrap()
    .expect("overlapping traversals");
    assert!(overlap.minimum.gap_bounds[0] <= 1.8 + 2e-2);
    assert!((0. ..=1.).contains(&overlap.minimum.witness_parameter));
    assert!(overlap.witness_time_bounds[0] <= overlap.witness_time_bounds[1]);
    let partition = partition_scheduled_curve_clearance(
        [segment(&first), segment(&second)],
        [0., 0.],
        [0.1, 0.1],
        1e-2,
        WORK,
    )
    .unwrap()
    .expect("overlap partition");
    assert!(!partition.cells.is_empty());
    for cell in &partition.cells {
        assert!(cell.time_endpoint_bounds[0][0] <= cell.time_endpoint_bounds[1][1]);
        assert!(matches!(
            cell.status,
            DirectionalMotionStatus::Within
                | DirectionalMotionStatus::Exceeds
                | DirectionalMotionStatus::Undetermined
        ));
    }
    let holds = measure_scheduled_clearance_with_holds(
        [segment(&first), segment(&second)],
        [0., 0.],
        [0.1, 0.1],
        1e-2,
        WORK,
    )
    .unwrap();
    assert!(holds.gap_bounds[0] <= 1.8 + 2e-2);
    assert!(holds.work_cells > 0);
    let hold_partition = partition_scheduled_clearance_with_holds(
        [segment(&first), segment(&second)],
        [0., 0.],
        [0.1, 0.1],
        1e-2,
        WORK,
    )
    .unwrap();
    assert!(!hold_partition.cells.is_empty());
    // Disjoint schedules have no overlap.
    assert!(
        measure_scheduled_curve_clearance(
            [segment(&first), segment(&second)],
            [10., 0.],
            [0.1, 0.1],
            1e-2,
            WORK
        )
        .unwrap()
        .is_none()
    );
    assert!(
        partition_scheduled_curve_clearance(
            [segment(&first), segment(&second)],
            [10., 0.],
            [0.1, 0.1],
            1e-2,
            WORK
        )
        .unwrap()
        .is_none()
    );
    // Refusals: invalid tolerances and negative radii.
    assert!(measure_scheduled_tools_clearance(&tools, 0., WORK).is_err());
    assert!(
        measure_scheduled_curve_clearance(
            [segment(&first), segment(&second)],
            [0., 0.],
            [-1., 0.1],
            1e-2,
            WORK
        )
        .is_err()
    );
}
