//! Excessively redundant contracts for linearly varying tool-radius clearance
//! partitions and minimum-gap measurements against spherical/mixed obstacles.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    SphericalObstacle, ToolpathObstacle, measure_minimum_variable_radius_spherical_clearance,
    measure_minimum_variable_radius_toolpath_clearance,
    partition_variable_radius_spherical_clearance, partition_variable_radius_toolpath_clearance,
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

fn assert_contains(bounds: [f64; 2], expected: f64, tolerance: f64, what: &str) {
    assert!(
        bounds[0] <= expected + tolerance && expected - tolerance <= bounds[1],
        "{what}: {expected} not in {bounds:?}"
    );
}

#[test]
fn variable_radius_partitions_bound_the_gap() {
    let curve = line3([0., 0., 0.], [1., 0., 0.]);
    let sphere = SphericalObstacle {
        center: &[0.5, 1., 0.],
        radius: 0.2,
    };
    // Tool radius varies [0, 0.4] over the window: gap in [0.4, 0.9180...]
    // (the upper enclosure grows with the parameter cell).
    let partition = partition_variable_radius_spherical_clearance(
        &curve,
        [0., 1.],
        &[sphere],
        [0., 0.4],
        1e-3,
        WORK,
    )
    .unwrap();
    assert!(!partition.cells.is_empty());
    assert!(partition.work_obstacle_cells > 0);
    for cell in &partition.cells {
        assert_eq!(cell.gap_bounds.len(), 1);
        let gap = cell.gap_bounds[0];
        assert!(gap[0] <= gap[1]);
        assert!(
            gap[0] >= 0.4 - 1e-3 && gap[1] <= 0.919 + 1e-3,
            "gap {gap:?}"
        );
    }
    // Mixed toolpath obstacle scene classifies the same geometry.
    let mixed = [ToolpathObstacle::Sphere(sphere)];
    let partition = partition_variable_radius_toolpath_clearance(
        &curve,
        [0., 1.],
        &mixed,
        [0., 0.4],
        1e-3,
        WORK,
    )
    .unwrap();
    for cell in &partition.cells {
        assert_eq!(cell.gap_bounds.len(), 1);
    }
    // Refusals: empty scenes, negative radii, too small budgets.
    assert!(
        partition_variable_radius_spherical_clearance(&curve, [0., 1.], &[], [0., 0.4], 1e-3, WORK)
            .is_err()
    );
    assert!(
        partition_variable_radius_spherical_clearance(
            &curve,
            [0., 1.],
            &[sphere],
            [-1., 0.4],
            1e-3,
            WORK
        )
        .is_err()
    );
    assert!(
        partition_variable_radius_spherical_clearance(
            &curve,
            [0., 1.],
            &[sphere, sphere],
            [0., 0.4],
            1e-3,
            1
        )
        .is_err()
    );
}

#[test]
fn minimum_variable_radius_gap_is_measured_at_the_shared_parameter() {
    let curve = line3([0., 0., 0.], [1., 0., 0.]);
    let sphere = SphericalObstacle {
        center: &[0.5, 1., 0.],
        radius: 0.2,
    };
    // The minimum balances the increasing tool radius against the sphere
    // distance: gap(t) = sqrt((t-1/2)^2+1) - 0.2 - 0.4 t, minimized near
    // t = 0.9365 with value 0.5165.
    let report = measure_minimum_variable_radius_spherical_clearance(
        &curve,
        [0., 1.],
        &[sphere],
        [0., 0.4],
        1e-3,
        WORK,
    )
    .unwrap();
    assert_contains(
        report.gap_bounds,
        0.5165,
        2e-3,
        "variable radius minimum gap",
    );
    assert!((report.witness_parameter - 0.9365).abs() <= 1e-2);
    assert!(report.work_obstacle_cells > 0);
    // The mixed scene reports the same minimum.
    let mixed = [ToolpathObstacle::Sphere(sphere)];
    let report = measure_minimum_variable_radius_toolpath_clearance(
        &curve,
        [0., 1.],
        &mixed,
        [0., 0.4],
        1e-3,
        WORK,
    )
    .unwrap();
    assert_contains(report.gap_bounds, 0.5165, 2e-3, "mixed variable radius gap");
    // A huge tool radius penetrates the obstacle: nonpositive gap interval.
    let report = measure_minimum_variable_radius_spherical_clearance(
        &curve,
        [0., 1.],
        &[sphere],
        [2., 2.],
        1e-3,
        WORK,
    )
    .unwrap();
    assert!(report.gap_bounds[0] <= 0., "{:?}", report.gap_bounds);
    // Refusals: invalid tolerances and empty scenes.
    assert!(
        measure_minimum_variable_radius_spherical_clearance(
            &curve,
            [0., 1.],
            &[sphere],
            [0., 0.4],
            0.,
            WORK
        )
        .is_err()
    );
    assert!(
        measure_minimum_variable_radius_toolpath_clearance(
            &curve,
            [0., 1.],
            &[],
            [0., 0.4],
            1e-3,
            WORK
        )
        .is_err()
    );
}
