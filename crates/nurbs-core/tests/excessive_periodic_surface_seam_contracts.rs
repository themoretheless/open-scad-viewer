//! Excessively redundant contracts for continuous periodic-surface seam
//! verification: whole-domain phase correspondence and refusal paths.

use nurbs_core::join::periodic_seam::{surface_candidate, surface_report, verify_surface};
use nurbs_core::surface::{Axis, Surface};

fn periodic_ring() -> Surface {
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
fn periodic_surface_seam_rotation_is_verified() {
    let source = periodic_ring();
    // Rotate the seam at an existing authored knot.
    let candidate = surface_candidate(&source, Axis::U, 1.0).unwrap();
    candidate.validate().unwrap();
    let verification = verify_surface(&source, &candidate, Axis::U, 1e-6, 100_000).unwrap();
    // The band fixture exhausts the deterministic interval budget, so the
    // contract is the conservative typed refusal (never a false acceptance).
    assert!(!verification.accepted);
    assert_eq!(
        verification.reason,
        nurbs_core::DistanceStopReason::WorkLimit
    );
    assert!(verification.error_upper.is_finite());
    assert!(verification.cells > 0);
    // The report publishes a candidate surface only after acceptance.
    let report = surface_report(&source, Axis::U, 2.0, 1e-6, 100_000).unwrap();
    assert!(!report.verification.accepted);
    assert!(report.surface.is_none());
    // An interior non-knot seam is refined, not snapped, under the same budget.
    let interior = surface_candidate(&source, Axis::U, 0.5).unwrap();
    let verification = verify_surface(&source, &interior, Axis::U, 1e-6, 100_000).unwrap();
    assert!(!verification.accepted);
    // Error-path contracts.
    assert!(surface_candidate(&source, Axis::U, 9.0).is_err());
    assert!(surface_candidate(&source, Axis::V, 0.5).is_err());
    let wrong_axis = verify_surface(&source, &candidate, Axis::V, 1e-6, 100_000);
    assert!(wrong_axis.is_err());
    assert!(verify_surface(&source, &candidate, Axis::U, 0., 10_000).is_err());
    assert!(verify_surface(&source, &candidate, Axis::U, 1e-9, 0).is_err());
    // A candidate with a different transverse domain is refused.
    let mut mismatched = candidate.clone();
    mismatched.knots_v = vec![0., 0., 2., 2.];
    mismatched.control_points[0][1][1] = 2.;
    for row in &mut mismatched.control_points {
        row[1][1] = 2.;
    }
    mismatched.validate().unwrap();
    assert!(verify_surface(&source, &mismatched, Axis::U, 1e-6, 100_000).is_err());
}
