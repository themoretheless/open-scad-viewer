//! Excessively redundant contracts for timed toolpath chain clearance:
//! minimum gap witnesses, violation durations, first confirmed violation and
//! the elapsed-time clearance timeline.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    FirstToolpathChainViolation, SphericalObstacle, TimedMotionSegment, ToolpathObstacle,
    first_toolpath_chain_violation, measure_minimum_toolpath_chain_clearance,
    measure_toolpath_chain_violation_duration, toolpath_chain_clearance_timeline,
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

#[test]
fn chain_minimum_witness_and_violations() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([1., 0., 0.], [2., 0., 0.]);
    let segments = [
        TimedMotionSegment {
            curve: &first,
            interval: [0., 1.],
            duration: 1.,
        },
        TimedMotionSegment {
            curve: &second,
            interval: [0., 1.],
            duration: 1.,
        },
    ];
    let sphere = SphericalObstacle {
        center: &[0.5, 1., 0.],
        radius: 0.2,
    };
    let obstacles = [ToolpathObstacle::Sphere(sphere)];
    // Minimum gap 1 - 0.2 = 0.8 is attained on the first segment at t = 0.5.
    let report =
        measure_minimum_toolpath_chain_clearance(&segments, &obstacles, 0., 1e-3, WORK).unwrap();
    assert!(report.gap_bounds[0] <= 0.8 + 2e-3 && report.gap_bounds[1] >= 0.8 - 2e-3);
    assert_eq!(report.witness_segment, 0);
    assert_eq!(report.witness_obstacle, 0);
    // The witness parameter is a source parameter and the witness time an
    // elapsed chain time within the authored duration.
    let witness = report.witness_parameter;
    assert!((0. ..=1.).contains(&witness));
    let time = report.witness_time_bounds;
    assert!(time[0] <= time[1]);
    assert!(time[0] >= -1e-6 && time[1] <= 2. + 1e-6);
    assert!(report.work_obstacle_cells > 0);
    // Margin 1.5 exceeds the gap: the whole chain violates.
    let duration =
        measure_toolpath_chain_violation_duration(&segments, &obstacles, 0., 1.5, 1e-3, WORK)
            .unwrap();
    assert_eq!(duration.segments.len(), 2);
    for segment in &duration.segments {
        let bounds = segment.bounds;
        assert!(bounds[0] <= bounds[1], "{bounds:?}");
        assert!(bounds[0] >= -1e-6 && bounds[1] <= 1. + 1e-6, "{bounds:?}");
        // A positive violation is confirmed on each segment.
        assert!(bounds[1] > 0., "{bounds:?}");
    }
    let total = duration.total.bounds;
    assert!(total[0] <= total[1], "{total:?}");
    assert!(total[1] <= 2. + 1e-6, "{total:?}");
    // Margin 0.5 is below the gap: no violation duration.
    let clear =
        measure_toolpath_chain_violation_duration(&segments, &obstacles, 0., 0.5, 1e-3, WORK)
            .unwrap();
    assert_eq!(clear.total.bounds, [0., 0.]);
    // The first violation is confirmed on the first segment.
    match first_toolpath_chain_violation(&segments, &obstacles, 0., 1.5, 1e-3, WORK).unwrap() {
        FirstToolpathChainViolation::Confirmed {
            time_bounds,
            earliest_segment,
            witness_segment,
            ..
        } => {
            assert_eq!(witness_segment, 0);
            assert_eq!(earliest_segment, 0);
            assert!(time_bounds[0] <= time_bounds[1]);
        }
        other => panic!("expected a confirmed violation, got {other:?}"),
    }
    let none = first_toolpath_chain_violation(&segments, &obstacles, 0., 0.5, 1e-3, WORK).unwrap();
    assert_eq!(none, FirstToolpathChainViolation::Clear);
    // The timeline covers both segment clocks with nonempty intervals.
    let timeline =
        toolpath_chain_clearance_timeline(&segments, &obstacles, 0., 1.5, 1e-3, WORK).unwrap();
    assert!(!timeline.intervals.is_empty());
    assert!(timeline.work_obstacle_cells > 0);
    for interval in &timeline.intervals {
        assert!(interval.segment_index < 2);
        assert!(interval.parameter_interval[0] <= interval.parameter_interval[1]);
        assert!(interval.time_endpoint_bounds[0][0] <= interval.time_endpoint_bounds[1][1]);
    }
    // Refusals: empty segments/obstacles and invalid tolerances.
    assert!(measure_minimum_toolpath_chain_clearance(&[], &obstacles, 0., 1e-3, WORK).is_err());
    assert!(measure_minimum_toolpath_chain_clearance(&segments, &[], 0., 1e-3, WORK).is_err());
    assert!(measure_minimum_toolpath_chain_clearance(&segments, &obstacles, 0., 0., WORK).is_err());
}
