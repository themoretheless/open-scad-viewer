//! Excessively redundant contracts for spatial separation certificates:
//! exact separating-normal proofs, tube-pair/bundle signed margins, and
//! curve/surface + surface/surface minimum-clearance decisions.
//!
//! Parallel lines one and three units apart give the exact margins and
//! decisions; a separating normal proves or fails the threshold exactly.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    ClearanceDecision, inspect_curve_surface_clearance, inspect_surface_surface_clearance,
    prove_spatial_contour_clearance_along, tube_bundle_clearance, tube_pair_clearance,
};
use nurbs_core::surface::Surface;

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

fn plate(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn closed_rect(y0: f64, y1: f64) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 4., 4.],
        control_points: vec![
            vec![0., y0, 0.],
            vec![1., y0, 0.],
            vec![1., y1, 0.],
            vec![0., y1, 0.],
            vec![0., y0, 0.],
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
fn separating_normals_and_tubes_publish_exact_margins() {
    let lower = line3([0., 0., 0.], [1., 0., 0.]);
    let upper = line3([0., 1., 0.], [1., 1., 0.]);
    // Closed spatial contours separated by two units in Y: the Y normal
    // passes 1.5 but fails 3; the X normal cannot separate them.
    let lower_loop = closed_rect(-2., -1.);
    let upper_loop = closed_rect(1., 2.);
    assert!(
        prove_spatial_contour_clearance_along(&lower_loop, &upper_loop, [0., 1., 0.], 1.5).unwrap()
    );
    assert!(
        !prove_spatial_contour_clearance_along(&lower_loop, &upper_loop, [0., 1., 0.], 3.).unwrap()
    );
    assert!(
        !prove_spatial_contour_clearance_along(&lower_loop, &upper_loop, [1., 0., 0.], 1.5)
            .unwrap()
    );
    // Tube pair: unit centreline distance minus (0.5 + 0.25) = 0.25.
    let pair = tube_pair_clearance((&lower, 0.5), (&upper, 0.25), 1e-6, WORK).unwrap();
    assert_contains(pair.signed_margin_mm, 0.25, 1e-3, "tube pair margin");
    // Penetrating tubes give a negative margin interval.
    let pair = tube_pair_clearance((&lower, 2.), (&upper, 1.), 1e-6, WORK).unwrap();
    assert_contains(pair.signed_margin_mm, -2., 1e-3, "penetrating tube margin");
    // Bundle of three routes keeps the least margin pair.
    let third = line3([0., 3., 0.], [1., 3., 0.]);
    let bundle =
        tube_bundle_clearance(&[(&lower, 0.1), (&upper, 0.1), (&third, 0.1)], 1e-6, WORK).unwrap();
    assert_contains(bundle.signed_margin_mm, 0.8, 1e-3, "bundle margin");
    assert!(bundle.witness_pair[0] < bundle.witness_pair[1]);
    assert!(bundle.work_cells > 0);
    // Refusals: invalid normals/clearances, negative radii, 2D centerlines.
    assert!(
        prove_spatial_contour_clearance_along(&lower_loop, &upper_loop, [0., 0., 0.], 1.5).is_err()
    );
    assert!(
        prove_spatial_contour_clearance_along(&lower_loop, &upper_loop, [0., 1., 0.], -1.).is_err()
    );
    assert!(tube_pair_clearance((&lower, -1.), (&upper, 0.), 1e-6, WORK).is_err());
    assert!(tube_bundle_clearance(&[(&lower, 0.)], 1e-6, WORK).is_err());
}

#[test]
fn curve_and_surface_clearance_decisions_follow_the_threshold() {
    let surface = plate(0.);
    let raised = line3([0.2, 0.5, 1.], [0.8, 0.5, 1.]);
    let (decision, report) =
        inspect_curve_surface_clearance(&raised, &surface, 0.5, 1e-6, WORK).unwrap();
    assert_eq!(decision, ClearanceDecision::MeetsMinimum);
    assert!(report.distance_interval[0] <= 1. && 1. <= report.distance_interval[1]);
    let (decision, _) = inspect_curve_surface_clearance(&raised, &surface, 2., 1e-6, WORK).unwrap();
    assert_eq!(decision, ClearanceDecision::BelowMinimum);
    // Surface/surface decisions use the same inclusive threshold.
    let upper = plate(1.);
    let (decision, report) =
        inspect_surface_surface_clearance(&surface, &upper, 0.5, 1e-6, WORK).unwrap();
    assert_eq!(decision, ClearanceDecision::MeetsMinimum);
    assert!(report.distance_interval_mm[0] <= 1. && 1. <= report.distance_interval_mm[1]);
    let (decision, _) =
        inspect_surface_surface_clearance(&surface, &upper, 2., 1e-6, WORK).unwrap();
    assert_eq!(decision, ClearanceDecision::BelowMinimum);
    // Refusals: negative minimum and invalid tolerances.
    assert!(inspect_curve_surface_clearance(&raised, &surface, -1., 1e-6, WORK).is_err());
    assert!(inspect_curve_surface_clearance(&raised, &surface, 0.5, 0., WORK).is_err());
    assert!(inspect_surface_surface_clearance(&surface, &upper, -1., 1e-6, WORK).is_err());
}
