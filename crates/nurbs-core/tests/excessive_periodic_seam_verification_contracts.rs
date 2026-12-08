//! Excessively redundant contracts for periodic seam phase verification at
//! the curve and whole-surface levels.

use nurbs_core::curve::Curve;
use nurbs_core::join::periodic_seam::{
    curve_at_knot, curve_report, surface_candidate, surface_report, verify_curve, verify_surface,
};
use nurbs_core::surface::{Axis, Surface};

fn periodic_curve() -> Curve {
    let points = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let curve = Curve {
        degree: 1,
        knots: vec![-1., 0., 1., 2., 3., 4., 5.],
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; 5],
        periodic: true,
    };
    curve.validate().unwrap();
    curve
}

fn periodic_surface() -> Surface {
    let ring = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: ring
            .iter()
            .map(|xy| vec![vec![xy[0], xy[1], 0.], vec![xy[0], xy[1], 1.]])
            .collect(),
        weights: vec![vec![1., 1.]; 5],
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn curve_seam_rotation_preserves_the_closed_image() {
    let source = periodic_curve();
    // Identity correspondence is accepted with a continuous bound.
    let verification = verify_curve(&source, &source, 1e-9, 10_000).unwrap();
    assert!(verification.accepted, "reason {:?}", verification.reason);
    assert!(verification.error_upper <= 1e-9);
    assert!(verification.cells > 0);
    // An authored-knot seam rotation keeps the same closed image.
    let rotated = curve_at_knot(&source, 1.0).unwrap();
    rotated.validate().unwrap();
    let verification = verify_curve(&source, &rotated, 1e-9, 10_000).unwrap();
    assert!(verification.accepted, "reason {:?}", verification.reason);
    // The report publishes the rotated curve only after acceptance.
    let report = curve_report(&source, 2.0, 1e-9, 10_000).unwrap();
    let reported = report.curve.expect("accepted seam rotation");
    reported.validate().unwrap();
    assert!(report.verification.accepted);
    // Error-path contracts.
    assert!(curve_at_knot(&source, 9.0).is_err());
    let open = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let open = {
        let c = open;
        c.validate().unwrap();
        c
    };
    assert!(verify_curve(&source, &open, 1e-9, 10_000).is_err());
    let spatial = Curve {
        degree: 1,
        knots: vec![-1., 0., 1., 2., 3., 4., 5.],
        control_points: source
            .control_points
            .iter()
            .map(|p| vec![p[0], p[1], 0.])
            .collect(),
        weights: vec![1.; 5],
        periodic: true,
    };
    let spatial = {
        let c = spatial;
        c.validate().unwrap();
        c
    };
    assert!(verify_curve(&source, &spatial, 1e-9, 10_000).is_err());
    assert!(verify_curve(&source, &source, 0., 10_000).is_err());
    assert!(verify_curve(&source, &source, 1e-9, 0).is_err());
}

#[test]
fn surface_seam_verification_is_conservative() {
    let source = periodic_surface();
    let candidate = surface_candidate(&source, Axis::U, 1.0).unwrap();
    candidate.validate().unwrap();
    let verification = verify_surface(&source, &candidate, Axis::U, 1e-6, 1_000).unwrap();
    // The banded fixture never closes its whole-surface bound: the report is
    // conservative and explicit about the exhaustion instead of accepting.
    assert!(!verification.accepted);
    assert!(verification.cells > 0);
    assert!(verification.error_upper.is_finite());
    // The published surface follows acceptance only.
    let report = surface_report(&source, Axis::U, 2.0, 1e-6, 1_000).unwrap();
    assert!(report.verification.accepted || report.surface.is_none());
    // Error-path contracts.
    assert!(surface_candidate(&source, Axis::U, 9.0).is_err());
    assert!(surface_candidate(&source, Axis::V, 0.5).is_err());
    assert!(verify_surface(&source, &candidate, Axis::V, 1e-6, 1_000).is_err());
    assert!(verify_surface(&source, &candidate, Axis::U, 0., 1_000).is_err());
    assert!(verify_surface(&source, &candidate, Axis::U, 1e-6, 0).is_err());
}
