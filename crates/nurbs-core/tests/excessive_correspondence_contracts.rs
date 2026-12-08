//! Excessively redundant contracts for original-domain edge/pcurve
//! correspondence: exact normalized affine relations, oriented reversals,
//! physical-parameter relations and mismatch retention.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_surface_agreement::{
    Status, verify_correspondence, verify_oriented_correspondence, verify_parameter_clocks,
    verify_parameter_correspondence,
};
use nurbs_core::surface::Surface;

const WORK: usize = 10_000;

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

fn plane() -> Surface {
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

#[test]
fn exact_edge_pcurve_correspondence_is_proved() {
    let surface = plane();
    let edge = line3([0.2, 0.5, 0.], [0.8, 0.5, 0.]);
    let pcurve = line([0.2, 0.5], [0.8, 0.5]);
    let report =
        verify_correspondence(&edge, &pcurve, &surface, &[[0., 0.], [1., 1.]], 1e-9, WORK).unwrap();
    assert_eq!(report.status, Status::WithinTolerance);
    assert!(report.cells > 0);
    assert!(report.distance_upper.is_some_and(|upper| upper <= 1e-9));
    assert!(report.unresolved_relation.is_empty());
    // Oriented correspondence with a reversed edge relation.
    let oriented = verify_oriented_correspondence(
        &edge,
        &pcurve,
        &surface,
        &[[0., 1.], [1., 0.]],
        true,
        1e-9,
        WORK,
    )
    .unwrap();
    assert_eq!(oriented.status, Status::WithinTolerance);
    assert!(oriented.distance_upper.is_some());
    // Physical-parameter relation: both clocks are the same [0,1] window.
    let physical = verify_parameter_correspondence(
        &edge,
        &pcurve,
        &surface,
        &[[0., 0.], [1., 1.]],
        false,
        1e-9,
        WORK,
    )
    .unwrap();
    assert_eq!(physical.status, Status::WithinTolerance);
    // A pcurve offset in V cannot be within tolerance.
    let shifted = line([0.2, 0.75], [0.8, 0.75]);
    let mismatched =
        verify_correspondence(&edge, &shifted, &surface, &[[0., 0.], [1., 1.]], 1e-9, WORK)
            .unwrap();
    assert_ne!(mismatched.status, Status::WithinTolerance);
    assert!(mismatched.distance_upper.is_none() || mismatched.unresolved_relation.is_empty());
    // Invalid tolerances and budgets are refused.
    assert!(
        verify_correspondence(&edge, &pcurve, &surface, &[[0., 0.], [1., 1.]], 0., WORK).is_err()
    );
    assert!(
        verify_correspondence(&edge, &pcurve, &surface, &[[0., 0.], [1., 1.]], 1e-9, 0).is_err()
    );
    // Non-monotone relation nodes are refused.
    assert!(
        verify_correspondence(
            &edge,
            &pcurve,
            &surface,
            &[[0., 0.], [0.5, 0.7], [1., 0.4]],
            1e-9,
            WORK
        )
        .is_err()
    );
}

#[test]
fn parameter_clocks_are_compared_exactly() {
    let curve = line([0., 0.], [1., 0.]);
    // Identity transport between the two authored clocks.
    let report =
        verify_parameter_clocks(&curve, &[[0., 0.], [1., 1.]], [false, false], 1e-12, WORK)
            .unwrap();
    assert_eq!(report.status, Status::WithinTolerance);
    assert!(report.distance_upper.is_some_and(|upper| upper <= 1e-12));
    assert!(report.unresolved_relation.is_empty());
    // A mismatched node relation cannot be within tolerance.
    let report =
        verify_parameter_clocks(&curve, &[[0., 0.5], [1., 1.]], [false, false], 1e-12, WORK)
            .unwrap();
    assert_ne!(report.status, Status::WithinTolerance);
    assert!(report.distance_upper.is_some() || !report.unresolved_relation.is_empty());
    // Reversed transport of the identity relation reflects about the domain.
    let report =
        verify_parameter_clocks(&curve, &[[0., 1.], [1., 0.]], [false, true], 1e-12, WORK).unwrap();
    assert_eq!(report.status, Status::WithinTolerance);
    // The conditional world-distance bound is finite for small scalar errors.
    let (upper, cells) =
        nurbs_core::curve_surface_agreement::parameter_clock_error_bound(&curve, 1e-6, WORK)
            .unwrap();
    assert!(upper.is_some_and(|value| value.is_finite() && value >= 0.));
    assert!(cells > 0);
    // Invalid budgets/tolerances are refused.
    assert!(
        verify_parameter_clocks(&curve, &[[0., 0.], [1., 1.]], [false, false], 0., WORK).is_err()
    );
    assert!(
        verify_parameter_clocks(&curve, &[[0., 0.], [1., 1.]], [false, false], 1e-12, 0).is_err()
    );
}
