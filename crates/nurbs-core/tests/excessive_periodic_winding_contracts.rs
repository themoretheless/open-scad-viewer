//! Excessively redundant contracts for periodized winding queries over the
//! complete two-dimensional UV image lattice.
//!
//! A counter-clockwise unit square inside a unit chart has winding +1 at its
//! centre (and -1 reversed, 0 outside every image); open contours cannot
//! certify closure and return no winding.

use nurbs_core::core::curve::Curve;
use nurbs_core::periodic_trim::{PeriodicWindingReason, inspect_periodic_winding};

fn square(corners: [[f64; 2]; 4]) -> Vec<Curve> {
    let mut controls: Vec<Vec<f64>> = corners.iter().map(|corner| corner.to_vec()).collect();
    controls.push(corners[0].to_vec());
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 4., 4.],
        control_points: controls,
        weights: vec![1.; 5],
        periodic: false,
    };
    curve.validate().unwrap();
    vec![curve]
}

fn ccw_square() -> Vec<Curve> {
    square([[0., 0.], [1., 0.], [1., 1.], [0., 1.]])
}

fn reversed_square() -> Vec<Curve> {
    square([[0., 1.], [1., 1.], [1., 0.], [0., 0.]])
}

const CHART: [[f64; 2]; 2] = [[0., 1.], [0., 1.]];

#[test]
fn winding_counts_the_original_image_only() {
    let loops = [ccw_square()];
    let report = inspect_periodic_winding(&loops, CHART, [0.5, 0.5], 1e-6, 4096, 100_000).unwrap();
    assert_eq!(report.reason, PeriodicWindingReason::Complete);
    assert_eq!(report.winding, Some(1));
    assert!(!report.images.is_empty());
    assert!(report.required_images.is_some());
    for image in &report.images {
        assert!(image.query[0][0] <= image.query[0][1]);
        assert!(image.query[1][0] <= image.query[1][1]);
    }
    // Reversing the contour flips the sign.
    let loops = [reversed_square()];
    let report = inspect_periodic_winding(&loops, CHART, [0.5, 0.5], 1e-6, 4096, 100_000).unwrap();
    assert_eq!(report.reason, PeriodicWindingReason::Complete);
    assert_eq!(report.winding, Some(-1));
    // With a two-unit chart period the shifted copies no longer cover the
    // query point, so the total winding is zero.
    let wide_chart = [[0., 2.], [0., 2.]];
    let loops = [ccw_square()];
    let report =
        inspect_periodic_winding(&loops, wide_chart, [1.5, 1.5], 1e-6, 4096, 100_000).unwrap();
    assert_eq!(report.reason, PeriodicWindingReason::Complete);
    assert_eq!(report.winding, Some(0));
}

#[test]
fn open_contours_and_limits_are_explicit() {
    // An open contour cannot prove closure: no winding is fabricated.
    let open = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    open.validate().unwrap();
    let loops = [vec![open]];
    let report = inspect_periodic_winding(&loops, CHART, [0.5, 0.5], 1e-6, 4096, 100_000).unwrap();
    assert_eq!(report.reason, PeriodicWindingReason::ClosureUnproven);
    assert!(report.winding.is_none());
    // Invalid tolerances and budgets are typed errors.
    let loops = [ccw_square()];
    assert!(inspect_periodic_winding(&loops, CHART, [0.5, 0.5], 0., 16, 10_000).is_err());
    assert!(inspect_periodic_winding(&loops, CHART, [0.5, 0.5], 1e-6, 0, 10_000).is_err());
    assert!(inspect_periodic_winding(&loops, CHART, [0.5, 0.5], 1e-6, 16, 0).is_err());
    assert!(inspect_periodic_winding(&[], CHART, [0.5, 0.5], 1e-6, 4096, 100_000).is_err());
}
