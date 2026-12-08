//! Excessively redundant contracts for swept-ball capsule/box clearance and
//! convex workspace partitions along planar curves.
//!
//! Analytic gaps are exact for the chosen axis-parallel fixtures: a line one
//! unit above a unit-radius capsule/box sees gap 1 - r_obstacle - r_tool, and
//! a segment inside a slab of half-spaces is partitioned as contained.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{BoxObstacle, CapsuleObstacle, WorkspaceHalfSpace};
use nurbs_core::curve_measure::{
    measure_minimum_box_clearance, measure_minimum_capsule_clearance,
    partition_curve_convex_workspace,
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
fn capsule_and_box_clearance_match_axis_gaps() {
    let curve = line3([0., 1., 0.], [1., 1., 0.]);
    // Capsule along X with radius 0.2: gap = 1 - 0.2 - 0.1.
    let capsule = CapsuleObstacle {
        endpoints: [&[0., 0., 0.], &[1., 0., 0.]],
        radius: 0.2,
    };
    let report =
        measure_minimum_capsule_clearance(&curve, [0., 1.], &[capsule], 0.1, 1e-6, WORK).unwrap();
    assert_contains(report.gap_bounds, 0.7, 1e-3, "capsule gap");
    assert_eq!(report.witness_obstacle, 0);
    assert!(report.witness_parameter.is_finite());
    assert!(report.work_obstacle_cells > 0);
    // Box below the line: solid box occupies y in [-1,0]; gap = 1 - 0.1.
    let obstacle = BoxObstacle {
        minimum: &[0., -1., 0.],
        maximum: &[1., 0., 0.],
    };
    let report =
        measure_minimum_box_clearance(&curve, [0., 1.], &[obstacle], 0.1, 1e-6, WORK).unwrap();
    assert_contains(report.gap_bounds, 0.9, 1e-3, "box gap");
    // A penetrating tool reports a negative gap interval.
    let report =
        measure_minimum_box_clearance(&curve, [0., 1.], &[obstacle], 2., 1e-3, WORK).unwrap();
    assert!(
        report.gap_bounds[0] < 0.,
        "penetration {:?}",
        report.gap_bounds
    );
    // Refusals: empty obstacle sets, negative radius and zero budgets.
    assert!(measure_minimum_capsule_clearance(&curve, [0., 1.], &[], 0.1, 1e-6, WORK).is_err());
    assert!(
        measure_minimum_capsule_clearance(&curve, [0., 1.], &[capsule], -1., 1e-6, WORK).is_err()
    );
    assert!(measure_minimum_box_clearance(&curve, [0., 1.], &[obstacle], 0.1, 1e-6, 0).is_err());
}

#[test]
fn convex_workspace_partition_covers_the_segment() {
    let curve = line3([0., 0., 0.], [1., 0., 0.]);
    // Slab 0 <= x <= 1 expressed as two half-spaces.
    let planes = [
        WorkspaceHalfSpace {
            normal: &[-1., 0., 0.],
            offset: 0.,
        },
        WorkspaceHalfSpace {
            normal: &[1., 0., 0.],
            offset: -1.,
        },
    ];
    let partition =
        partition_curve_convex_workspace(&curve, [0., 1.], &planes, 1e-6, WORK).unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.work_plane_cells > 0);
    for cell in &partition.cells {
        assert_eq!(cell.plane_residuals.len(), 2);
        for residual in &cell.plane_residuals {
            assert!(residual[0] <= residual[1] + 1e-12);
        }
        assert!(cell.parameter_interval[0] <= cell.parameter_interval[1]);
    }
    // A plane that excludes the whole segment is reported by a positive residual.
    let outside = [WorkspaceHalfSpace {
        normal: &[1., 0., 0.],
        offset: 2.,
    }];
    let partition =
        partition_curve_convex_workspace(&curve, [0., 1.], &outside, 1e-6, WORK).unwrap();
    for cell in &partition.cells {
        let residual = cell.plane_residuals[0];
        // The whole cell lies on one strict side of the plane.
        assert!(
            residual[0] > 0. || residual[1] < 0.,
            "excluded cell {residual:?}"
        );
    }
    // Refusals: zero budget, non-finite normal.
    assert!(partition_curve_convex_workspace(&curve, [0., 1.], &planes, 1e-6, 0).is_err());
    let invalid = [WorkspaceHalfSpace {
        normal: &[f64::NAN, 0., 0.],
        offset: 0.,
    }];
    assert!(partition_curve_convex_workspace(&curve, [0., 1.], &invalid, 1e-6, WORK).is_err());
}
