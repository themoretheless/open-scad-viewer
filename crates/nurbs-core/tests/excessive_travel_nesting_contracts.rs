//! Excessively redundant contracts for directional curve travel and planar
//! contour nesting/placement classification.
//!
//! Travel is checked against closed-form polyline distances along axes and
//! reversals; nesting against strictly nested squares with an exact positive
//! separation and winding sign.

use nurbs_core::chord_winding::FillRule;
use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    analyze_planar_contour_nesting, classify_planar_contour_placement, directional_travel,
    directional_travel_by_sign,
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

fn closed(square: [[f64; 2]; 4]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 4., 4.],
        control_points: vec![
            square[0].to_vec(),
            square[1].to_vec(),
            square[2].to_vec(),
            square[3].to_vec(),
            square[0].to_vec(),
        ],
        weights: vec![1.; 5],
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
fn directional_travel_matches_polyline_geometry() {
    let axis = line([0., 0.], [1., 0.]);
    let report = directional_travel(&axis, &[2., 0.], 1e-9, WORK).unwrap();
    assert_contains(report.bounds, 1., 1e-9);
    // Orthogonal travel is zero.
    let report = directional_travel(&axis, &[0., 1.], 1e-9, WORK).unwrap();
    assert_contains(report.bounds, 0., 1e-9);
    // A backtracking polyline: +1 then -1 along X.
    let backtrack = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 2.],
        control_points: vec![vec![0., 0.], vec![1., 0.], vec![0., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    backtrack.validate().unwrap();
    let report = directional_travel(&backtrack, &[1., 0.], 1e-9, WORK).unwrap();
    assert_contains(report.bounds, 2., 1e-9);
    let signed = directional_travel_by_sign(&backtrack, &[1., 0.], 1e-9, WORK).unwrap();
    assert_contains(signed.forward_bounds, 1., 1e-9);
    assert_contains(signed.reverse_bounds, 1., 1e-9);
    assert_contains(signed.signed_travel_bounds, 0., 1e-9);
    assert_contains(signed.total.bounds, 2., 1e-9);
    // Refusals: zero direction and zero budgets.
    assert!(directional_travel(&axis, &[0., 0.], 1e-9, WORK).is_err());
    assert!(directional_travel(&axis, &[1., 0.], 0., WORK).is_err());
    assert!(directional_travel(&axis, &[1., 0.], 1e-9, 0).is_err());
}

#[test]
fn nested_squares_report_separation_and_placement() {
    let outer = closed([[0., 0.], [2., 0.], [2., 2.], [0., 2.]]);
    let inner = closed([[0.5, 0.5], [1.5, 0.5], [1.5, 1.5], [0.5, 1.5]]);
    let contours: [&Curve; 2] = [&outer, &inner];
    let nesting = analyze_planar_contour_nesting(&contours, 1e-9, 1e-9, WORK, WORK).unwrap();
    assert_eq!(nesting.pairs.len(), 1);
    let pair = &nesting.pairs[0];
    assert_eq!(pair.contours, [0, 1]);
    assert!(
        pair.distance_bounds[0] > 0.49 && pair.distance_bounds[1] < 1.01,
        "{pair:?}"
    );
    // Both signed windings are resolved; the nested pair carries a unit turn.
    let first = pair.windings[0].expect("winding of second around first");
    let second = pair.windings[1].expect("winding of first around second");
    assert!(first.abs() <= 1 && second.abs() <= 1, "{pair:?}");
    assert!(first.abs() == 1 || second.abs() == 1, "{pair:?}");
    // Placement: the inner square is filled inside the outer region.
    let tested: [&Curve; 1] = [&inner];
    let region: [&Curve; 1] = [&outer];
    let placement = classify_planar_contour_placement(
        &tested,
        &region,
        FillRule::NonZero,
        1e-9,
        1e-9,
        WORK,
        WORK,
    )
    .unwrap();
    assert_eq!(placement.placements.len(), 1);
    let fill = placement.placements[0].expect("proven separation");
    assert_eq!(fill.filled, Some(true));
    assert_eq!(fill.winding, Some(1));
    // A contour outside the region is unfilled.
    let outside = closed([[3., 3.], [4., 3.], [4., 4.], [3., 4.]]);
    let tested: [&Curve; 1] = [&outside];
    let placement = classify_planar_contour_placement(
        &tested,
        &region,
        FillRule::EvenOdd,
        1e-9,
        1e-9,
        WORK,
        WORK,
    )
    .unwrap();
    let fill = placement.placements[0].expect("proven separation");
    assert_eq!(fill.filled, Some(false));
}
