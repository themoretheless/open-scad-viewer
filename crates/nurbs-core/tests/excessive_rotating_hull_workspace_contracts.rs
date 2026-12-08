//! Excessively redundant contracts for rotating planar hull workspace
//! containment and the minimum signed clearance lanes.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    DirectionalMotionStatus, WorkspaceHalfSpace,
    measure_minimum_planar_rotating_hull_workspace_clearance,
    measure_minimum_planar_rotating_profiled_hull_workspace_clearance,
    measure_minimum_profiled_radius_workspace_clearance,
    measure_minimum_profiled_rounded_hull_workspace_clearance,
    partition_planar_rotating_hull_workspace, partition_planar_rotating_profiled_hull_workspace,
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

fn assert_contains(bounds: [f64; 2], expected: f64, tolerance: f64, what: &str) {
    assert!(
        bounds[0] <= expected + tolerance && expected - tolerance <= bounds[1],
        "{what}: {expected} not in {bounds:?}"
    );
}

#[test]
fn rotating_hull_containment_and_minimum_clearance() {
    let position = line2([0., 0.], [1., 0.]);
    let direction = line2([1., 0.], [1., 0.]);
    let plane = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: 0.,
    }];
    let vertices: [&[f64]; 1] = [&[0., 0.25]];
    let partition = partition_planar_rotating_hull_workspace(
        &position,
        &direction,
        [0., 1.],
        &plane,
        &vertices,
        1e-3,
        WORK,
    )
    .unwrap();
    assert!(!partition.cells.is_empty());
    for cell in &partition.cells {
        assert_contains(
            cell.plane_residuals[0],
            0.25,
            1e-9,
            "rotating hull residual",
        );
        assert_eq!(cell.status, DirectionalMotionStatus::Exceeds);
    }
    // Minimum clearance: 0 - support 0.25 = -0.25.
    let clearance = measure_minimum_planar_rotating_hull_workspace_clearance(
        &position,
        &direction,
        [0., 1.],
        &plane,
        &vertices,
        1e-3,
        WORK,
    )
    .unwrap();
    assert_contains(clearance.gap_bounds, -0.25, 1e-3, "rotating hull clearance");
    assert_eq!(clearance.witness_plane, 0);
    assert!((0. ..=1.).contains(&clearance.witness_parameter));
    assert!(clearance.work_plane_cells > 0);
    // Profiled rotating hull: radius 0 -> 0.1 deepens the minimum to -0.35.
    let profile = [(0., 0.), (1., 0.1)];
    let partition = partition_planar_rotating_profiled_hull_workspace(
        &position, &direction, &profile, &plane, &vertices, 1e-3, WORK,
    )
    .unwrap();
    assert!(!partition.cells.is_empty());
    let clearance = measure_minimum_planar_rotating_profiled_hull_workspace_clearance(
        &position, &direction, &profile, &plane, &vertices, 1e-3, WORK,
    )
    .unwrap();
    assert_contains(
        clearance.gap_bounds,
        -0.35,
        1e-3,
        "profiled rotating clearance",
    );
    // Refusals: empty hull and zero orientation.
    assert!(
        partition_planar_rotating_hull_workspace(
            &position,
            &direction,
            [0., 1.],
            &plane,
            &[],
            1e-3,
            WORK
        )
        .is_err()
    );
    let zero = line2([0., 0.], [0., 0.]);
    assert!(
        measure_minimum_planar_rotating_hull_workspace_clearance(
            &position,
            &zero,
            [0., 1.],
            &plane,
            &vertices,
            1e-3,
            WORK
        )
        .is_err()
    );
}

#[test]
fn profiled_ball_and_hull_minimum_clearances() {
    let position = line2([0., 0.], [1., 0.]);
    let plane = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: 0.,
    }];
    // Ball radius 0 -> 0.2: minimum signed clearance -0.2 at t = 1.
    let ball = measure_minimum_profiled_radius_workspace_clearance(
        &position,
        &[(0., 0.), (1., 0.2)],
        &plane,
        1e-3,
        WORK,
    )
    .unwrap();
    assert_contains(ball.gap_bounds, -0.2, 1e-3, "profiled ball clearance");
    assert_eq!(ball.witness_plane, 0);
    assert!(ball.work_plane_cells > 0);
    // Hull offset 0.25 rounded by radius 0 -> 0.1: -0.35.
    let hull = measure_minimum_profiled_rounded_hull_workspace_clearance(
        &position,
        &[(0., 0.), (1., 0.1)],
        &plane,
        &[&[0., 0.25]],
        1e-3,
        WORK,
    )
    .unwrap();
    assert_contains(hull.gap_bounds, -0.35, 1e-3, "profiled hull clearance");
    // A loose plane keeps a positive clearance.
    let loose = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: 2.,
    }];
    let ball = measure_minimum_profiled_radius_workspace_clearance(
        &position,
        &[(0., 0.), (1., 0.2)],
        &loose,
        1e-3,
        WORK,
    )
    .unwrap();
    assert_contains(ball.gap_bounds, 1.8, 1e-3, "loose profiled clearance");
    // Refusals: invalid tolerance and empty planes.
    assert!(
        measure_minimum_profiled_radius_workspace_clearance(
            &position,
            &[(0., 0.), (1., 0.2)],
            &plane,
            0.,
            WORK
        )
        .is_err()
    );
    assert!(
        measure_minimum_profiled_radius_workspace_clearance(
            &position,
            &[(0., 0.), (1., 0.2)],
            &[],
            1e-3,
            WORK
        )
        .is_err()
    );
}
