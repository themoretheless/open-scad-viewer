//! Excessively redundant contracts for synchronized curve clearance and
//! planar contour fill centroid/central moments.
//!
//! Two parallel lines one unit apart with authored ball radii have the exact
//! synchronized gap 1 - r1 - r2; the unit square has centroid (0.5, 0.5) and
//! central moments (1/12, 0, 1/12) in model units.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    measure_planar_contour_fill_central_moments, measure_planar_contour_fill_centroid,
    measure_synchronized_curve_clearance,
};

const WORK: usize = 100_000;

fn line(a: [f64; 2], b: [f64; 2]) -> Curve {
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

fn unit_square() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 4., 4.],
        control_points: vec![
            vec![0., 0.],
            vec![1., 0.],
            vec![1., 1.],
            vec![0., 1.],
            vec![0., 0.],
        ],
        weights: vec![1.; 5],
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
fn synchronized_clearance_encloses_the_parallel_gap() {
    let lower = line([0., 0.], [1., 0.]);
    let upper = line([0., 1.], [1., 1.]);
    let report =
        measure_synchronized_curve_clearance([&lower, &upper], [0., 1.], [0.1, 0.2], 1e-6, WORK)
            .unwrap();
    assert_contains(report.gap_bounds, 0.7, 1e-3, "synchronized gap");
    assert!(report.witness_parameter.is_finite());
    assert!(report.work_cells > 0);
    // Touching balls report a zero gap interval.
    let report =
        measure_synchronized_curve_clearance([&lower, &upper], [0., 1.], [0.5, 0.5], 1e-6, WORK)
            .unwrap();
    assert_contains(report.gap_bounds, 0., 1e-3, "touching gap");
    // Refusals: invalid budgets and negative radii.
    assert!(
        measure_synchronized_curve_clearance([&lower, &upper], [0., 1.], [0., 0.], 0., WORK)
            .is_err()
    );
    assert!(
        measure_synchronized_curve_clearance([&lower, &upper], [0., 1.], [0., 0.], 1e-6, 0)
            .is_err()
    );
    assert!(
        measure_synchronized_curve_clearance([&lower, &upper], [0., 1.], [-1., 0.], 1e-6, WORK)
            .is_err()
    );
}

#[test]
fn contour_moments_match_the_unit_square() {
    let square = unit_square();
    let contours: [&Curve; 1] = [&square];
    let centroid =
        measure_planar_contour_fill_centroid(&contours, 1e-9, 1e-9, WORK, WORK, WORK, WORK)
            .unwrap();
    assert_contains(centroid.area_bounds, 1., 1e-3, "fill area");
    assert_contains(centroid.centroid_bounds[0], 0.5, 1e-3, "centroid x");
    assert_contains(centroid.centroid_bounds[1], 0.5, 1e-3, "centroid y");
    let moments =
        measure_planar_contour_fill_central_moments(&contours, 1e-9, 1e-9, WORK, WORK, WORK, WORK)
            .unwrap();
    assert_contains(moments.area_bounds, 1., 1e-3, "moment area");
    assert_contains(moments.central_moment_bounds[0], 1. / 12., 1e-3, "Ixx");
    assert_contains(moments.central_moment_bounds[1], 0., 1e-3, "Ixy");
    assert_contains(moments.central_moment_bounds[2], 1. / 12., 1e-3, "Iyy");
    // An open contour cannot certify a positive filled area.
    let open = line([0., 0.], [1., 0.]);
    let open_set: [&Curve; 1] = [&open];
    assert!(
        measure_planar_contour_fill_centroid(&open_set, 1e-9, 1e-9, WORK, WORK, WORK, WORK)
            .is_err()
    );
    // Zero budgets are refused.
    assert!(
        measure_planar_contour_fill_centroid(&contours, 1e-9, 1e-9, 0, WORK, WORK, WORK).is_err()
    );
}
