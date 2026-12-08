//! Excessively redundant contracts for rotating planar tool-hull obstacle
//! clearance: separating-plane proofs, vertex-contact proofs, rounding-only
//! undetermined cells and the profiled contact-witness lanes.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    DirectionalMotionStatus, WorkspaceHalfSpace, partition_planar_rotating_hull_obstacle_clearance,
    partition_planar_rotating_profiled_hull_obstacle_asymmetric_contact,
    partition_planar_rotating_profiled_hull_obstacle_chord_contact,
    partition_planar_rotating_profiled_hull_obstacle_clearance,
    partition_planar_rotating_profiled_hull_obstacle_clipped_chord_contact,
    partition_planar_rotating_profiled_hull_obstacle_corner_contact,
    partition_planar_rotating_profiled_hull_obstacle_skew_contact,
    partition_planar_rotating_rounded_hull_obstacle_clearance,
};

const WORK: usize = 10_000;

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

#[test]
fn separating_planes_and_vertex_contacts_are_proved() {
    let position = line2([0., 0.], [1., 0.]);
    let direction = line2([1., 0.], [1., 0.]);
    let vertices: [&[f64]; 1] = [&[0., 0.]];
    // Obstacle below the tool path: every cell is strictly separated.
    let below = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: -0.5,
    }];
    let report = partition_planar_rotating_hull_obstacle_clearance(
        &position,
        &direction,
        [0., 1.],
        &[&below[..]],
        &vertices,
        1e-3,
        WORK,
    )
    .unwrap();
    assert!(!report.cells.is_empty());
    assert!(report.work_plane_cells > 0);
    for cell in &report.cells {
        assert_eq!(cell.obstacles.len(), 1);
        assert_eq!(cell.obstacles[0], DirectionalMotionStatus::Within);
        assert_eq!(cell.status, DirectionalMotionStatus::Within);
    }
    // Obstacle containing the path: the vertex witness proves contact.
    let inside = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: 0.5,
    }];
    let report = partition_planar_rotating_hull_obstacle_clearance(
        &position,
        &direction,
        [0., 1.],
        &[&inside[..]],
        &vertices,
        1e-3,
        WORK,
    )
    .unwrap();
    for cell in &report.cells {
        assert_eq!(cell.obstacles[0], DirectionalMotionStatus::Exceeds);
        assert_eq!(cell.status, DirectionalMotionStatus::Exceeds);
    }
    // Rounding-only contact at the obstacle boundary remains undetermined or
    // an explicit contact, never a false clearance.
    let boundary = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: -0.05,
    }];
    let report = partition_planar_rotating_rounded_hull_obstacle_clearance(
        &position,
        &direction,
        [0., 1.],
        &[&boundary[..]],
        &vertices,
        0.1,
        1e-3,
        WORK,
    )
    .unwrap();
    for cell in &report.cells {
        assert_ne!(cell.status, DirectionalMotionStatus::Within);
    }
    // Invalid tolerances and budgets are refused.
    assert!(
        partition_planar_rotating_hull_obstacle_clearance(
            &position,
            &direction,
            [0., 1.],
            &[&below[..]],
            &vertices,
            0.,
            WORK
        )
        .is_err()
    );
    assert!(
        partition_planar_rotating_hull_obstacle_clearance(
            &position,
            &direction,
            [0., 1.],
            &[&below[..]],
            &vertices,
            1e-3,
            0
        )
        .is_err()
    );
}

#[test]
fn profiled_contact_witness_lanes_are_typed_partitions() {
    let position = line2([0., 0.], [1., 0.]);
    let direction = line2([1., 0.], [1., 0.]);
    let vertices: [&[f64]; 2] = [&[-0.2, 0.], &[0.2, 0.]];
    let profile = [(0., 0.05), (1., 0.05)];
    let inside = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: 0.05,
    }];
    let obstacles = [&inside[..]];
    let reports = [
        partition_planar_rotating_profiled_hull_obstacle_clearance(
            &position, &direction, &profile, &obstacles, &vertices, 1e-3, WORK,
        ),
        partition_planar_rotating_profiled_hull_obstacle_corner_contact(
            &position, &direction, &profile, &obstacles, &vertices, 1e-3, WORK,
        ),
        partition_planar_rotating_profiled_hull_obstacle_asymmetric_contact(
            &position, &direction, &profile, &obstacles, &vertices, 1e-3, WORK,
        ),
        partition_planar_rotating_profiled_hull_obstacle_skew_contact(
            &position, &direction, &profile, &obstacles, &vertices, 1e-3, WORK,
        ),
        partition_planar_rotating_profiled_hull_obstacle_chord_contact(
            &position, &direction, &profile, &obstacles, &vertices, 1e-3, WORK,
        ),
        partition_planar_rotating_profiled_hull_obstacle_clipped_chord_contact(
            &position, &direction, &profile, &obstacles, &vertices, 1e-3, WORK,
        ),
    ];
    for report in reports {
        let report = report.unwrap();
        assert!(!report.cells.is_empty());
        assert!(report.work_plane_cells > 0);
        for cell in &report.cells {
            assert_eq!(cell.obstacles.len(), 1);
            assert!(matches!(
                cell.status,
                DirectionalMotionStatus::Within
                    | DirectionalMotionStatus::Exceeds
                    | DirectionalMotionStatus::Undetermined
            ));
        }
    }
}
