//! Excessively redundant contracts for original rational surface-normal
//! fields along pcurves: secant error bounds and conservative normal ranges.
//!
//! A plane chart has the constant +Z normal, so endpoints and ranges must
//! enclose it and the whole-interval secant error must be near zero; a curved
//! graph still publishes finite bounds over its varying normal.

use nurbs_core::analysis::surface_normal_trace::{inspect, range_bounds};
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;

const WORK: usize = 100_000;

fn plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn graph() -> Surface {
    nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [1., 0., 1., 0., 0., 0.]).unwrap()
}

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
fn plane_normal_trace_is_constant_and_tight() {
    let surface = plate();
    let pcurve = line2([0., 0.5], [1., 0.5]);
    let report = inspect(&pcurve, &surface, [0., 1.], false, WORK).unwrap();
    assert_eq!(report.reason, "complete-original-normal-secant-bound");
    let endpoints = report.endpoints.expect("endpoint normal bounds");
    for normal in endpoints {
        assert_contains(normal[0], 0., 1e-9, "normal x");
        assert_contains(normal[1], 0., 1e-9, "normal y");
        assert_contains(normal[2], 1., 1e-9, "normal z");
    }
    let second = report
        .second_derivative_bounds
        .expect("second derivative bounds");
    for entry in second {
        assert!(
            entry[0].abs() <= 1e-6 && entry[1].abs() <= 1e-6,
            "{entry:?}"
        );
    }
    let error = report.secant_error_upper.expect("secant error");
    assert!(error.is_finite() && error <= 1e-6, "error {error}");
    assert!(report.cells <= WORK);
    // Reversed traversal swaps the endpoint order but keeps the field.
    let reversed = inspect(&pcurve, &surface, [0., 1.], true, WORK).unwrap();
    let reversed_endpoints = reversed.endpoints.expect("reversed endpoints");
    assert_contains(reversed_endpoints[0][2], 1., 1e-9, "reversed normal z");
}

#[test]
fn curved_graph_normal_ranges_are_bounded() {
    let surface = graph();
    let pcurve = line2([0., 0.], [1., 0.]);
    let report = inspect(&pcurve, &surface, [0., 1.], false, WORK).unwrap();
    assert_eq!(report.reason, "complete-original-normal-secant-bound");
    assert!(report.secant_error_upper.unwrap().is_finite());
    let range = range_bounds(&pcurve, &surface, [0., 1.], false, WORK).unwrap();
    assert!(range.normal.is_some(), "range reason {}", range.reason);
    let normal = range.normal.unwrap();
    for axis in normal {
        assert!(axis[0] <= axis[1]);
    }
    assert!(range.cells <= WORK);
    // Invalid intervals and charts are typed refusals.
    assert!(inspect(&pcurve, &surface, [0.5, 0.5], false, WORK).is_err());
    assert!(range_bounds(&pcurve, &surface, [0.6, 0.5], false, WORK).is_err());
    let outside = line2([2., 0.], [3., 0.]);
    assert!(inspect(&outside, &surface, [0., 1.], false, WORK).is_err());
}
