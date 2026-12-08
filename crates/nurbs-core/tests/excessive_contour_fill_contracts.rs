//! Excessively redundant contracts for planar contour winding/fill queries
//! from the original knot spans.
//!
//! The counter-clockwise unit square winds +1 around interior points and 0
//! around exterior ones, under both NonZero and EvenOdd fill rules; reversed
//! winding flips the sign.

use nurbs_core::chord_winding::FillRule;
use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    classify_planar_curve_fill, classify_planar_curve_fill_over_box,
    measure_planar_curve_winding_about_point, measure_planar_curve_winding_over_box,
};

const WORK: usize = 10_000;

fn square(corners: [[f64; 2]; 4]) -> Curve {
    let mut controls: Vec<Vec<f64>> = corners.iter().map(|c| c.to_vec()).collect();
    controls.push(corners[0].to_vec());
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 4., 4.],
        control_points: controls,
        weights: vec![1.; 5],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn ccw() -> Curve {
    square([[0., 0.], [1., 0.], [1., 1.], [0., 1.]])
}

fn cw() -> Curve {
    square([[0., 1.], [1., 1.], [1., 0.], [0., 0.]])
}

#[test]
fn winding_about_points_and_boxes_matches_orientation() {
    let report = measure_planar_curve_winding_about_point(&ccw(), [0.5, 0.5], 1e-6, WORK).unwrap();
    assert_eq!(report.winding, Some(1));
    assert!(report.travel.work_cells > 0);
    let reversed = measure_planar_curve_winding_about_point(&cw(), [0.5, 0.5], 1e-6, WORK).unwrap();
    assert_eq!(reversed.winding, Some(-1));
    let outside = measure_planar_curve_winding_about_point(&ccw(), [2.5, 2.5], 1e-6, WORK).unwrap();
    assert_eq!(outside.winding, Some(0));
    // A box inside the square keeps the same winding.
    let boxed = measure_planar_curve_winding_over_box(&ccw(), [[0.4, 0.4], [0.6, 0.6]], 1e-6, WORK)
        .unwrap();
    assert_eq!(boxed.winding, Some(1));
    // Refusals: open contour and non-finite point.
    let open = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(measure_planar_curve_winding_about_point(&open, [0.5, 0.5], 1e-6, WORK).is_err());
    assert!(measure_planar_curve_winding_about_point(&ccw(), [f64::NAN, 0.5], 1e-6, WORK).is_err());
}

#[test]
fn fill_classification_follows_the_rule() {
    let curve = ccw();
    let contours: [&Curve; 1] = [&curve];
    for rule in [FillRule::NonZero, FillRule::EvenOdd] {
        let inside = classify_planar_curve_fill(&contours, [0.5, 0.5], rule, 1e-6, WORK).unwrap();
        assert_eq!(inside.winding, Some(1));
        assert_eq!(inside.filled, Some(true));
        assert!(inside.work_cells > 0);
        let outside = classify_planar_curve_fill(&contours, [2.5, 2.5], rule, 1e-6, WORK).unwrap();
        assert_eq!(outside.winding, Some(0));
        assert_eq!(outside.filled, Some(false));
    }
    // A box strictly inside the fill certifies the same decision.
    let boxed = classify_planar_curve_fill_over_box(
        &contours,
        [[0.4, 0.4], [0.6, 0.6]],
        FillRule::NonZero,
        1e-3,
        WORK,
    )
    .unwrap();
    assert_eq!(boxed.filled, Some(true));
    // A box crossing the contour cannot certify a fill: either a typed error
    // or an explicit non-filled/unresolved report.
    match classify_planar_curve_fill_over_box(
        &contours,
        [[-0.5, 0.4], [0.5, 0.6]],
        FillRule::NonZero,
        1e-3,
        WORK,
    ) {
        Ok(report) => assert_ne!(report.filled, Some(true)),
        Err(error) => assert_eq!(error.code, "NURBS_RESOURCE_LIMIT"),
    }
}
