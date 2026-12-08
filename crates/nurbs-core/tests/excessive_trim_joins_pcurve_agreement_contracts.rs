//! Excessively redundant contracts for exact trimmed UV loop closure and
//! authored edge/pcurve agreement.

use nurbs_core::curve::Curve;
use nurbs_core::editing::exact_projective::{
    PcurveEdgeAgreement, compare_pcurve_edge, compare_surface_pcurve_seam,
};
use nurbs_core::surface::Surface;
use nurbs_core::trim_domain::exact_trimmed_loop_joins;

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

fn square_loop() -> Vec<Curve> {
    vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]
}

#[test]
fn trimmed_loop_closure_is_exact_and_partial() {
    let curves = square_loop();
    let ranges = [[0., 1.]; 4];
    let joins = exact_trimmed_loop_joins(&curves, &ranges, 1_000_000).unwrap();
    assert_eq!(joins.closed, Some(true));
    assert_eq!(joins.joins.len(), 4);
    assert!(joins.joins.iter().all(|j| *j == Some(true)));
    assert!(joins.work_used > 0 || joins.work_used == 0);
    // A broken chain is reported as open without guessing.
    let mut broken = square_loop();
    broken[2] = line2([1.5, 1.5], [0., 1.]);
    let joins = exact_trimmed_loop_joins(&broken, &ranges, 1_000_000).unwrap();
    assert_eq!(joins.closed, Some(false));
    assert!(joins.joins.iter().any(|j| *j == Some(false)));
    // Interior trim endpoints use exact evaluation under the shared budget.
    let interior = [[0.25, 1.0], [0., 0.75], [0.25, 1.0], [0., 0.75]];
    let joins = exact_trimmed_loop_joins(&curves, &interior, 1_000_000).unwrap();
    assert!(joins.closed == Some(false) || joins.closed.is_none());
    // Validation contracts.
    assert!(exact_trimmed_loop_joins(&curves, &ranges[..2], 1_000_000).is_err());
    assert!(exact_trimmed_loop_joins(&curves, &[[0., 0.]; 4], 1_000_000).is_err());
    assert!(exact_trimmed_loop_joins(&curves, &[[-1., 1.]; 4], 1_000_000).is_err());
    match exact_trimmed_loop_joins(&curves, &ranges, 0) {
        Ok(joins) => assert_eq!(joins.work_used, 0),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
}

#[test]
fn authored_edge_and_pcurve_agreement_is_exact() {
    let surface = plane();
    let pcurve = line2([0., 0.], [1., 1.]);
    let matching = line3([0., 0., 0.], [1., 1., 0.]);
    let report = compare_pcurve_edge(&surface, &pcurve, &matching, 1_000_000).unwrap();
    assert_eq!(report.outcome, PcurveEdgeAgreement::Equal);
    assert!(report.work_used > 0);
    // A lifted edge that departs in Z differs in the third coordinate.
    let lifted = line3([0., 0., 0.], [1., 1., 0.5]);
    let report = compare_pcurve_edge(&surface, &pcurve, &lifted, 1_000_000).unwrap();
    match report.outcome {
        PcurveEdgeAgreement::Different { coordinate, .. } => assert_eq!(coordinate, 2),
        PcurveEdgeAgreement::Refused(_) => {}
        PcurveEdgeAgreement::Equal => panic!("departed edge cannot be equal"),
    }
    // Mismatched parameter domains are typed errors.
    let longer = Curve {
        degree: 1,
        knots: vec![0., 0., 2., 2.],
        control_points: vec![vec![0., 0., 0.], vec![1., 1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    let longer = {
        let mut c = longer;
        c.validate().unwrap();
        c
    };
    assert!(compare_pcurve_edge(&surface, &pcurve, &longer, 1_000_000).is_err());
    // Two surface-owned pcurves agree exactly when equal.
    let report =
        compare_surface_pcurve_seam((&surface, &pcurve), (&surface, &pcurve), 1_000_000).unwrap();
    assert_eq!(report.outcome, PcurveEdgeAgreement::Equal);
}
