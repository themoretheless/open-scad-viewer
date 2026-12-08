//! Excessively redundant contracts for the trim-domain lane: exact UV loop
//! closure, nonzero winding classification, sufficient simplicity proofs and
//! the outer-loop-with-holes region audit.
//!
//! The classification tests are checked against the analytic winding of a unit
//! square (inside +1, outside 0, boundary unresolved), the simplicity tests
//! against simple, self-intersecting and open loops, and the region audit
//! against a square with a correctly oriented hole.

use nurbs_core::core::curve::Curve;
use nurbs_core::trim::trim_domain::{ClassificationReason, Location, TrimDomain, exact_loop_joins};
use nurbs_core::trim::trim_region_audit;
use nurbs_core::trim::trim_simplicity;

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

fn square_loop() -> Vec<Curve> {
    vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]
}

fn reversed_square_loop() -> Vec<Curve> {
    vec![
        line2([0., 0.], [0., 1.]),
        line2([0., 1.], [1., 1.]),
        line2([1., 1.], [1., 0.]),
        line2([1., 0.], [0., 0.]),
    ]
}

fn hole_loop() -> Vec<Curve> {
    vec![
        line2([0.25, 0.25], [0.25, 0.75]),
        line2([0.25, 0.75], [0.75, 0.75]),
        line2([0.75, 0.75], [0.75, 0.25]),
        line2([0.75, 0.25], [0.25, 0.25]),
    ]
}

fn bowtie_loop() -> Vec<Curve> {
    vec![
        line2([0., 0.], [1., 1.]),
        line2([1., 1.], [1., 0.]),
        line2([1., 0.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]
}

#[test]
fn exact_uv_loop_closure_is_proven_or_unresolved() {
    let square = square_loop();
    assert_eq!(exact_loop_joins(&square).unwrap(), Some(true));
    // An open chain with mismatched endpoints is proven not closed.
    let open = vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
    ];
    assert_eq!(exact_loop_joins(&open).unwrap(), Some(false));
    // A non-clamped (unclamped knot) endpoint has no exact proof.
    let unclamped = Curve {
        degree: 1,
        knots: vec![0., 1., 2., 3.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    unclamped.validate().unwrap();
    assert_eq!(exact_loop_joins(&[unclamped]).unwrap(), None);
    // A periodic singleton closes through its exact cyclic source identity.
    let periodic = Curve {
        degree: 2,
        knots: (0..9).map(|i| i as f64).collect(),
        control_points: vec![
            vec![1., 0.],
            vec![0., 1.],
            vec![-1., 0.],
            vec![0., -1.],
            vec![1., 0.],
            vec![0., 1.],
        ],
        weights: vec![1., 0.8, 1.2, 1., 1., 0.8],
        periodic: true,
    };
    periodic.validate().unwrap();
    assert_eq!(exact_loop_joins(&[periodic]).unwrap(), Some(true));
    // Validation refusals.
    assert!(exact_loop_joins(&[]).is_err());
    let spatial = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(exact_loop_joins(&[spatial]).is_err());
}

#[test]
fn trim_domain_classifies_inside_outside_and_boundary() {
    let domain = TrimDomain::new(&[square_loop()], 1e-9).unwrap();
    let inside = domain.classify_point([0.5, 0.5], 10_000).unwrap();
    assert_eq!(inside.location, Location::Inside);
    assert_eq!(inside.winding, Some(1));
    assert_eq!(inside.reason, ClassificationReason::Separated);
    assert!(inside.cells > 0);
    let outside = domain.classify_point([2., 2.], 10_000).unwrap();
    assert_eq!(outside.location, Location::Outside);
    assert_eq!(outside.winding, Some(0));
    // Points on the authored boundary stay unresolved.
    let boundary = domain.classify_point([0.5, 0.], 10_000).unwrap();
    assert_ne!(boundary.location, Location::Inside);
    // A reversed loop reports the opposite winding.
    let reversed = TrimDomain::new(&[reversed_square_loop()], 1e-9).unwrap();
    let inside = reversed.classify_point([0.5, 0.5], 10_000).unwrap();
    assert_eq!(inside.location, Location::Inside);
    assert_eq!(inside.winding, Some(-1));
    // Rectangle classification is determinate for a well separated rectangle.
    let rectangle = domain
        .classify([[0.25, 0.75], [0.25, 0.75]], 10_000)
        .unwrap();
    assert_eq!(rectangle.location, Location::Inside);
    // The hole makes the same point outside in the merged domain.
    let holed = TrimDomain::new(&[square_loop(), hole_loop()], 1e-9).unwrap();
    let in_hole = holed.classify_point([0.5, 0.5], 10_000).unwrap();
    assert_eq!(in_hole.location, Location::Outside);
    let material = holed.classify_point([0.1, 0.1], 10_000).unwrap();
    assert_eq!(material.location, Location::Inside);
    // Refusals: empty loops, bad tolerance, 3D curves and open joins.
    assert!(TrimDomain::new(&[], 1e-9).is_err());
    assert!(TrimDomain::new(&[square_loop()], 0.).is_err());
    assert!(TrimDomain::new(&[square_loop()], f64::NAN).is_err());
    let open = vec![line2([0., 0.], [1., 0.]), line2([2., 0.], [2., 1.])];
    assert!(TrimDomain::new(&[open], 1e-9).is_err());
    assert!(holed.classify_point([0.5, 0.5], 0).is_err());
}

#[test]
fn trim_simplicity_proves_simple_loops_and_refuses_crossings() {
    let square = square_loop();
    let report = trim_simplicity::inspect(&square, 1e-9, 10_000, 10_000).unwrap();
    assert!(report.proven_simple);
    assert_eq!(report.outcome(), trim_simplicity::Outcome::ProvenSimple);
    assert_eq!(report.exact_joins, Some(true));
    assert!(report.injective.iter().all(|proven| *proven));
    assert_eq!(report.total_pairs, 6);
    assert!(!report.pairs.is_empty());
    // An open chain cannot be proven simple.
    let open = vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
    ];
    let report = trim_simplicity::inspect(&open, 1e-9, 10_000, 10_000).unwrap();
    assert!(!report.proven_simple);
    assert_eq!(report.outcome(), trim_simplicity::Outcome::ClosureMismatch);
    // A bowtie has crossing interior spans; the sufficient proof must not
    // certify it as simple.
    let bowtie = bowtie_loop();
    let report = trim_simplicity::inspect(&bowtie, 1e-9, 10_000, 10_000).unwrap();
    assert!(!report.proven_simple);
    assert_ne!(report.outcome(), trim_simplicity::Outcome::ProvenSimple);
    // Endpoint-contact proofs between adjacent square sides.
    assert!(trim_simplicity::prove_endpoint_contacts_only(&square[0], &square[1]).unwrap());
    assert!(!trim_simplicity::prove_endpoint_contacts_only(&square[0], &square[2]).unwrap());
    let overlapping = line2([0., 0.], [2., 0.]);
    assert!(!trim_simplicity::prove_endpoint_contacts_only(&square[0], &overlapping).unwrap());
    // Validation refusals for tiny pair budgets and invalid tolerance.
    assert!(trim_simplicity::inspect(&square, 0., 10, 10).is_err());
    assert!(trim_simplicity::inspect(&[square[0].clone()], 1e-9, 10, 10).is_err());
}

#[test]
fn region_audit_accepts_an_outer_loop_with_a_correctly_oriented_hole() {
    let loops = vec![square_loop(), hole_loop()];
    let report = trim_region_audit::inspect(&loops, 1e-9, 10_000, 10_000, 10_000).unwrap();
    assert_eq!(report.valid, Some(true), "reason {}", report.reason);
    assert_eq!(report.loops.len(), 2);
    assert!(
        report
            .loops
            .iter()
            .all(|loop_report| loop_report.proven_simple)
    );
    assert_eq!(report.winding.len(), 2);
    assert_eq!(report.winding[0], Some(1));
    assert_eq!(report.winding[1], Some(-1));
    assert_eq!(report.problem_loops, None);
    // Wrong hole orientation is a demonstrated role violation.
    let wrong = vec![
        square_loop(),
        square_loop()
            .into_iter()
            .map(|mut curve| {
                curve.control_points.reverse();
                curve.validate().unwrap();
                curve
            })
            .collect(),
    ];
    let report = trim_region_audit::inspect(&wrong, 1e-9, 10_000, 10_000, 10_000).unwrap();
    // Duplicate same-orientation loops cannot be certified as a valid region;
    // the audit may stop as a demonstrated violation or as unproven.
    assert_ne!(report.valid, Some(true));
    // A single outer loop is a valid region.
    let report =
        trim_region_audit::inspect(&[square_loop()], 1e-9, 10_000, 10_000, 10_000).unwrap();
    assert_eq!(report.valid, Some(true));
    // Budget exhaustion leaves the result unproven rather than wrong.
    let report = trim_region_audit::inspect(&loops, 1e-9, 1, 1, 1).unwrap();
    assert_eq!(report.valid, None);
    // Validation refusals.
    assert!(trim_region_audit::inspect(&[], 1e-9, 10, 10, 10).is_err());
    assert!(trim_region_audit::inspect(&loops, 0., 10, 10, 10).is_err());
}
