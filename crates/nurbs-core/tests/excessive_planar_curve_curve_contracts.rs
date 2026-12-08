//! Excessively redundant contracts for certified planar curve/curve crossing
//! reports: transversal crossings, disjoint pairs, identical overlap and
//! distinct-span self-crossings.
//!
//! Crossing lines have an exact parameter and position (0.5, 0.5); disjoint
//! and parallel pairs prove no crossing; the identical-curve shortcut reports
//! whole same-parameter overlap instead of fabricated roots.

use nurbs_core::core::curve::Curve;
use nurbs_core::intersection::{
    intersect_curve_curve_certified_report, intersect_distinct_spans_certified_report,
};

const WORK: usize = 10_000;

fn p3(a: [f64; 2]) -> Vec<f64> {
    vec![a[0], a[1], 0.]
}

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p3(a), p3(b)],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn assert_contains(bounds: [f64; 2], expected: f64, tolerance: f64) {
    assert!(
        bounds[0] <= expected + tolerance && expected - tolerance <= bounds[1],
        "{expected} not in {bounds:?}"
    );
}

#[test]
fn transversal_crossing_is_certified_once() {
    let first = line2([0., 0.], [1., 1.]);
    let second = line2([0., 1.], [1., 0.]);
    let report = intersect_curve_curve_certified_report(&first, &second, 1e-6, WORK).unwrap();
    assert!(report.complete, "unresolved {:?}", report.unresolved);
    assert_eq!(report.crossings.len(), 1);
    assert!(report.cells <= WORK);
    let crossing = &report.crossings[0];
    assert_contains(crossing.parameters[0], 0.5, 1e-6);
    assert_contains(crossing.parameters[1], 0.5, 1e-6);
    assert_contains(crossing.position_bounds[0], 0.5, 1e-6);
    assert_contains(crossing.position_bounds[1], 0.5, 1e-6);
    assert!(!report.identical_parameter_overlap);
    // Disjoint lines prove completeness with no crossings.
    let far = line2([0., 2.], [1., 3.]);
    let report = intersect_curve_curve_certified_report(&first, &far, 1e-6, WORK).unwrap();
    assert!(report.crossings.is_empty());
    assert!(report.complete);
    assert!(!report.identical_parameter_overlap);
    // Parallel lines likewise.
    let parallel = line2([0., 0.5], [1., 1.5]);
    let report = intersect_curve_curve_certified_report(&first, &parallel, 1e-6, WORK).unwrap();
    assert!(report.crossings.is_empty());
    // Literal identical definitions are overlap, not fabricated crossings.
    let report = intersect_curve_curve_certified_report(&first, &first, 1e-6, WORK).unwrap();
    assert!(report.identical_parameter_overlap);
    assert!(report.crossings.is_empty());
    // Refusals: invalid tolerance and budgets.
    assert!(intersect_curve_curve_certified_report(&first, &second, 0., WORK).is_err());
    assert!(intersect_curve_curve_certified_report(&first, &second, 1e-6, 0).is_err());
}

#[test]
fn distinct_spans_detect_interior_self_crossing() {
    // Polyline (0,0) -> (1,1) -> (0,1) -> (1,0): first and third spans cross
    // at (0.5, 0.5).
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 3.],
        control_points: vec![p3([0., 0.]), p3([1., 1.]), p3([0., 1.]), p3([1., 0.])],
        weights: vec![1.; 4],
        periodic: false,
    };
    curve.validate().unwrap();
    let report = intersect_distinct_spans_certified_report(&curve, 1e-6, WORK).unwrap();
    assert!(!report.crossings.is_empty(), "{report:?}");
    let crossing = report.crossings.iter().find(|crossing| {
        let contains = |bounds: [f64; 2], expected: f64| {
            bounds[0] <= expected + 1e-6 && expected - 1e-6 <= bounds[1]
        };
        contains(crossing.position_bounds[0], 0.5) && contains(crossing.position_bounds[1], 0.5)
    });
    assert!(crossing.is_some(), "{:?}", report.crossings);
    // A simple convex polyline has no distinct-span crossing.
    let simple = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 2.],
        control_points: vec![p3([0., 0.]), p3([1., 0.]), p3([1., 1.])],
        weights: vec![1.; 3],
        periodic: false,
    };
    simple.validate().unwrap();
    let report = intersect_distinct_spans_certified_report(&simple, 1e-6, WORK).unwrap();
    assert!(report.crossings.is_empty());
}
