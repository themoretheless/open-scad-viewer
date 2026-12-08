//! Excessively redundant contracts for ball/capsule/rounded-hull containment
//! in convex workspaces and their piecewise-linear radius profiles.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    DirectionalMotionStatus, WorkspaceCapsule, WorkspaceHalfSpace,
    partition_curve_ball_convex_workspace, partition_curve_capsule_convex_workspace,
    partition_curve_rounded_hull_workspace, partition_profiled_radius_convex_workspace,
    partition_profiled_rounded_hull_workspace,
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
fn ball_and_capsule_containment_use_the_support() {
    let curve = line2([0., 0.], [1., 0.]);
    // Plane y <= 0.2: center residual -0.2, ball support +0.5 -> exceeds.
    let tight = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: 0.2,
    }];
    let partition =
        partition_curve_ball_convex_workspace(&curve, [0., 1.], &tight, 0.5, 1e-3, WORK).unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.work_plane_cells > 0);
    for cell in &partition.cells {
        assert_eq!(cell.plane_residuals.len(), 1);
        assert_contains(cell.plane_residuals[0], 0.3, 1e-9, "ball residual");
        assert_eq!(cell.status, DirectionalMotionStatus::Exceeds);
    }
    // Plane y <= 1.0: residual -1 + 0.5 = -0.5 -> within.
    let loose = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: 1.,
    }];
    let partition =
        partition_curve_ball_convex_workspace(&curve, [0., 1.], &loose, 0.5, 1e-3, WORK).unwrap();
    for cell in &partition.cells {
        assert_eq!(cell.status, DirectionalMotionStatus::Within);
    }
    // Capsule with a fixed offset of 0.5 exceeds y <= 0.2 by 0.3.
    let capsule = WorkspaceCapsule {
        endpoint_offsets: [&[0., 0.5], &[0., 0.5]],
        radius: 0.,
    };
    let partition =
        partition_curve_capsule_convex_workspace(&curve, [0., 1.], &tight, capsule, 1e-3, WORK)
            .unwrap();
    for cell in &partition.cells {
        assert_contains(cell.plane_residuals[0], 0.3, 1e-9, "capsule residual");
    }
    // Refusals: negative radius and empty planes.
    assert!(
        partition_curve_ball_convex_workspace(&curve, [0., 1.], &tight, -1., 1e-3, WORK).is_err()
    );
    assert!(partition_curve_ball_convex_workspace(&curve, [0., 1.], &[], 0.5, 1e-3, WORK).is_err());
}

#[test]
fn rounded_hull_and_profiled_radii_partition_the_workspace() {
    let curve = line2([0., 0.], [1., 0.]);
    let tight = [WorkspaceHalfSpace {
        normal: &[0., 1.],
        offset: 0.2,
    }];
    // Hull vertex at 0.25 plus rounding 0.1: residual -0.2 + 0.35 = 0.15.
    let vertices: [&[f64]; 1] = [&[0., 0.25]];
    let partition = partition_curve_rounded_hull_workspace(
        &curve,
        [0., 1.],
        &tight,
        &vertices,
        0.1,
        1e-3,
        WORK,
    )
    .unwrap();
    for cell in &partition.cells {
        assert_contains(cell.plane_residuals[0], 0.15, 1e-9, "hull residual");
        assert_eq!(cell.status, DirectionalMotionStatus::Exceeds);
    }
    // Profile radius grows 0 -> 0.5: only part of the window exceeds.
    let profile = [(0., 0.), (1., 0.5)];
    let partition =
        partition_profiled_radius_convex_workspace(&curve, &profile, &tight, 1e-3, WORK).unwrap();
    assert!(!partition.cells.is_empty());
    for cell in &partition.cells {
        let residual = cell.plane_residuals[0];
        assert!(
            residual[0] <= 0.3 + 1e-9 && residual[1] >= -0.2 - 1e-9,
            "{residual:?}"
        );
    }
    let statuses: Vec<_> = partition.cells.iter().map(|cell| cell.status).collect();
    assert!(
        statuses
            .iter()
            .any(|status| *status != DirectionalMotionStatus::Within),
        "growing radius must eventually exceed the tight plane: {statuses:?}"
    );
    // The same profile combined with a rounded hull is accepted.
    let partition =
        partition_profiled_rounded_hull_workspace(&curve, &profile, &tight, &vertices, 1e-3, WORK)
            .unwrap();
    assert!(!partition.cells.is_empty());
    // Refusals: empty hull, descending profile, invalid planes.
    assert!(
        partition_curve_rounded_hull_workspace(&curve, [0., 1.], &tight, &[], 0.1, 1e-3, WORK)
            .is_err()
    );
    assert!(
        partition_profiled_radius_convex_workspace(
            &curve,
            &[(1., 0.), (0., 0.5)],
            &tight,
            1e-3,
            WORK
        )
        .is_err()
    );
}
