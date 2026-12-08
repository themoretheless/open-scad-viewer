//! Excessively redundant contracts for continuous offset candidates,
//! parametric proposals and quadrilateral-mapped offset candidates.

use nurbs_core::surface::Surface;
use nurbs_core::surface_offset::{
    CandidateStatus, ProposalLimits, ProposalStop, certify_candidate,
    certify_quadrilateral_candidate, propose_parametric_candidate,
};

fn plane(z: f64) -> Surface {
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

fn tilted(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z + 0.02], vec![1., 1., z + 0.02]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn continuous_candidates_are_certified_or_refused() {
    let source = plane(0.);
    let offset = plane(0.5);
    let within = certify_candidate(&source, &offset, 0.5, 1e-9, 10_000).unwrap();
    assert_eq!(within.status, CandidateStatus::Within);
    assert!(within.error_upper.unwrap() <= 1e-9);
    assert!(within.cells > 0);
    // A tilted candidate cannot be a normal offset.
    let tilted = certify_candidate(&source, &tilted(0.5), 0.5, 1e-9, 10_000).unwrap();
    assert!(tilted.status != CandidateStatus::Within);
    // Validation contracts.
    assert!(certify_candidate(&source, &offset, f64::NAN, 1e-9, 10_000).is_err());
    assert!(certify_candidate(&source, &offset, 0.5, 0., 10_000).is_err());
    assert!(certify_candidate(&source, &offset, 0.5, 1e-9, 0).is_err());
}

#[test]
fn parametric_cap_proposals_are_typed() {
    let source = plane(0.);
    // Identity-like UV map with the same natural domain.
    let map = Surface {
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
    map.validate().unwrap();
    let limits = ProposalLimits {
        max_degree: 8,
        ..ProposalLimits::default()
    };
    let report = propose_parametric_candidate(&source, &map, 0.5, 1e-6, limits).unwrap();
    assert!(report.evaluations > 0);
    assert!(report.coefficient_work > 0);
    assert!(!report.attempts.is_empty());
    let _ = report.stop;
    match report.stop {
        ProposalStop::Certified => {
            let cap = report.cap.expect("certified proposal carries a cap");
            cap.validate().unwrap();
        }
        ProposalStop::DegreeLimit
        | ProposalStop::EvaluationLimit
        | ProposalStop::CoefficientLimit
        | ProposalStop::ProofLimit => assert!(report.cap.is_none()),
    }
    // Validation contracts.
    assert!(propose_parametric_candidate(&source, &map, f64::NAN, 1e-6, limits).is_err());
    assert!(
        propose_parametric_candidate(
            &source,
            &map,
            0.5,
            1e-6,
            ProposalLimits {
                max_degree: 0,
                ..ProposalLimits::default()
            },
        )
        .is_err()
    );
}

#[test]
fn quadrilateral_candidates_are_certified() {
    let source = plane(0.);
    let candidate = plane(0.5);
    let certificate = certify_quadrilateral_candidate(
        &source,
        &candidate,
        [[[0., 0.], [0., 1.]], [[1., 0.], [1., 1.]]],
        0.5,
        1e-9,
        10_000,
    )
    .unwrap();
    assert_eq!(certificate.status, CandidateStatus::Within);
    assert!(certificate.error_upper.unwrap() <= 1e-9);
    assert!(certificate.cells > 0);
    // Folded quadrilaterals and invalid tolerances are refused.
    let folded = certify_quadrilateral_candidate(
        &source,
        &candidate,
        [[[0., 0.], [1., 1.]], [[1., 0.], [0., 1.]]],
        0.5,
        1e-9,
        10_000,
    );
    assert!(folded.is_err() || folded.unwrap().status != CandidateStatus::Within);
    assert!(
        certify_quadrilateral_candidate(
            &source,
            &candidate,
            [[[0., 0.], [0., 1.]], [[1., 0.], [1., 1.]]],
            0.5,
            -1.,
            10_000,
        )
        .is_err()
    );
}
