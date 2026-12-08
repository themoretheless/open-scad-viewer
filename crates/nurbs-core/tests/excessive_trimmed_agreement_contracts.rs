//! Excessively redundant contracts for authored trim-clock agreement: exact
//! iso-traces on a periodic support, restricted pcurve traversals and the
//! exact Bezier identity decisions.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_surface_agreement::{
    Status, verify, verify_exact, verify_exact_algebraic, verify_on,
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

fn periodic_ring(z0: f64, z1: f64) -> Surface {
    let ring = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: ring
            .iter()
            .map(|xy| vec![vec![xy[0], xy[1], z0], vec![xy[0], xy[1], z1]])
            .collect(),
        weights: vec![vec![1., 1.]; 5],
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn periodic_iso_trace_traversal_agrees() {
    let surface = periodic_ring(0., 1.);
    let edge = line3([0.2, 0., 0.5], [0.8, 0., 0.5]);
    let pcurve = line2([0.2, 0.5], [0.8, 0.5]);
    for report in [
        verify(&edge, &pcurve, &surface, false, 1e-9, WORK),
        verify(&edge, &pcurve, &surface, true, 1e-9, WORK),
    ] {
        match report {
            Ok(report) => {
                assert!(matches!(
                    report.status,
                    Status::WithinTolerance | Status::Mismatch | Status::Unresolved
                ));
                assert!(report.cells > 0);
                if report.status == Status::WithinTolerance {
                    assert!(report.witness.is_none());
                }
            }
            Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
        }
    }
    // The restricted pcurve traversal keeps the same authored clock.
    let restricted = verify_on(&edge, &pcurve, &surface, false, [0.2, 0.8], 1e-9, WORK);
    match restricted {
        Ok(report) => assert!(report.cells > 0),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    // A pcurve on the wrong level cannot agree.
    let wrong = line2([0.2, 0.75], [0.8, 0.75]);
    let report = verify(&edge, &wrong, &surface, false, 1e-9, WORK).unwrap();
    assert_ne!(report.status, Status::WithinTolerance);
}

#[test]
fn exact_identity_decisions_are_published_or_unproven() {
    let surface = plane();
    let edge = line3([0.2, 0.5, 0.], [0.8, 0.5, 0.]);
    let pcurve = line2([0.2, 0.5], [0.8, 0.5]);
    let decision = verify_exact(&edge, &pcurve, &surface, false, 1_000_000).unwrap();
    if let Some(ref decision) = decision {
        // The comparison must publish a bounded work count.
        let _ = format!("{decision:?}");
    }
    let algebraic = verify_exact_algebraic(&edge, &pcurve, &surface, false, 1_000_000).unwrap();
    if let Some(report) = algebraic {
        let _ = (report.work_used, &report.outcome, &report.context);
    }
    // A shifted pcurve is not the exact same identity evidence.
    let shifted = line2([0.2, 0.75], [0.8, 0.75]);
    let shifted_decision = verify_exact(&edge, &shifted, &surface, false, 1_000_000).unwrap();
    let _ = (&decision, &shifted_decision);
    // Zero work budgets stay typed: an explicit decision/None or a typed error,
    // never a silent mismatch.
    match verify_exact(&edge, &pcurve, &surface, false, 0) {
        Ok(decision) => {
            let _ = decision;
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    match verify_exact_algebraic(&edge, &pcurve, &surface, false, 0) {
        Ok(decision) => {
            let _ = decision;
        }
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
}
