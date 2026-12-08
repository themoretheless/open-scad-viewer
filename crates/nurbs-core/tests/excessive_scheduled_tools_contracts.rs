//! Excessively redundant contracts for scheduled multi-tool clearance
//! partitions: time-ordered pair cells, contact queries at absolute times and
//! peak simultaneous-contact bounds.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    DirectionalMotionStatus, ScheduledTool, TimedMotionSegment, partition_scheduled_tools_clearance,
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

fn tool<'a>(curve: &'a Curve) -> ScheduledTool<'a> {
    ScheduledTool {
        segment: TimedMotionSegment {
            curve,
            interval: [0., 1.],
            duration: 1.,
        },
        start_time: 0.,
        radius: 0.1,
    }
}

#[test]
fn scheduled_partitions_publish_time_ordered_cells() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([0., 2., 0.], [1., 2., 0.]);
    let tools = [tool(&first), tool(&second)];
    let partition = partition_scheduled_tools_clearance(&tools, 1e-2, WORK).unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.work_cells > 0);
    for cell in &partition.cells {
        assert_eq!(cell.tools, [0, 1]);
        let endpoints = cell.clearance.time_endpoint_bounds;
        assert!(endpoints[0][0] <= endpoints[1][1]);
    }
    // Two units apart: no contact at any time, and no peak contact pairs.
    let contacts = partition.contact_pairs_at_time(0.5).unwrap();
    assert!(contacts.confirmed.is_empty());
    assert!(contacts.possible.is_empty());
    assert_eq!(partition.peak_contact_pair_count_bounds(), [0, 0]);
    // Tools that pass through each other: clearance status becomes contact.
    let overlapping = line3([0., 0.1, 0.], [1., 0.1, 0.]);
    let close = [tool(&first), tool(&overlapping)];
    let partition = partition_scheduled_tools_clearance(&close, 1e-2, WORK).unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.cells.iter().any(|cell| {
        matches!(
            cell.clearance.status,
            DirectionalMotionStatus::Exceeds | DirectionalMotionStatus::Undetermined
        )
    }));
    let contacts = partition.contact_pairs_at_time(0.5).unwrap();
    assert!(contacts.confirmed.contains(&[0, 1]) || contacts.possible.contains(&[0, 1]));
    let peak = partition.peak_contact_pair_count_bounds();
    assert!(peak[0] <= peak[1]);
    // Invalid budgets and tolerances are refused.
    assert!(partition_scheduled_tools_clearance(&tools, 0., WORK).is_err());
    assert!(partition_scheduled_tools_clearance(&tools, 1e-2, 0).is_err());
    assert!(partition_scheduled_tools_clearance(&tools[..1], 1e-2, WORK).is_err());
}
