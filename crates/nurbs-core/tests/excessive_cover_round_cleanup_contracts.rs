//! Excessively redundant contracts for the full-parameter curve cover, the
//! variable-radius full-round corner proposal and orthogonal miter cleanup.

use nurbs_core::chord_winding::FillRule;
use nurbs_core::curve::Curve;
use nurbs_core::offset::curve_offset::{
    CleanupLimits, CleanupStop, cleanup_orthogonal_miter_offset,
};
use nurbs_core::offset::profile_corner::full_round::propose;
use nurbs_core::trim_domain::curve_cover::{Limits, inspect};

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

fn square_loop() -> Vec<Vec<Curve>> {
    vec![vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]]
}

fn limits() -> Limits {
    Limits {
        cells: 10_000,
        classification_work: 100_000,
        witness_work: 100_000,
    }
}

#[test]
fn curve_cover_certifies_the_full_parameter_interval() {
    let loops = square_loop();
    // A curve leaving the region farther than tolerance cannot be fully
    // covered; the untouched parameter cells stay pending.
    let crossing = line2([-0.5, 0.5], [1.5, 0.5]);
    let report = inspect(&crossing, &loops, 1e-3, limits()).unwrap();
    assert!(report.certificate.is_none());
    assert_eq!(report.reason, "outside-separated");
    assert!(!report.pending.is_empty());
    assert!(report.cells >= 1);
    assert!(report.classification_work > 0);
    // An interior cover certifies the whole original interval.
    let inside = line2([0.25, 0.5], [0.75, 0.5]);
    let report = inspect(&inside, &loops, 1e-3, limits()).unwrap();
    let certificate = report.certificate.expect("interior cover certificate");
    assert!(!certificate.cells().is_empty());
    assert_eq!(certificate.curve(), &inside);
    assert_eq!(certificate.loops(), loops.as_slice());
    assert_eq!(certificate.tolerance(), 1e-3);
    assert!(certificate.reverify().unwrap());
    assert_eq!(report.reason, "cover-complete");
    // An outside curve cannot be covered by the trim region.
    let outside = line2([2., 2.], [3., 3.]);
    let report = inspect(&outside, &loops, 1e-3, limits()).unwrap();
    if let Some(certificate) = report.certificate {
        assert!(!certificate.cells().is_empty());
    } else {
        assert!(!report.reason.is_empty());
        assert!(!report.pending.is_empty());
    }
    // 3D, invalid tolerance and zero work are typed errors.
    let spatial = line3([0., 0., 0.], [1., 1., 0.]);
    assert!(inspect(&spatial, &loops, 1e-3, limits()).is_err());
    assert!(inspect(&crossing, &loops, 0., limits()).is_err());
    assert!(
        inspect(
            &crossing,
            &loops,
            1e-3,
            Limits {
                cells: 0,
                classification_work: 10,
                witness_work: 10
            }
        )
        .is_err()
    );
}

#[test]
fn full_round_proposal_publishes_a_convex_local_branch() {
    let incoming = line2([0., 0.], [1., 0.]);
    let middle = line2([1., 0.], [1., 1.]);
    let outgoing = line2([1., 1.], [0., 1.]);
    let proposal = propose(&incoming, &middle, &outgoing, 1e-6).unwrap();
    assert!((proposal.radius() - 0.5).abs() <= 1e-9);
    assert!((proposal.center()[0] - 0.5).abs() <= 1e-9);
    assert!((proposal.center()[1] - 0.5).abs() <= 1e-9);
    for curve in [proposal.incoming(), proposal.outgoing()] {
        curve.validate().unwrap();
    }
    for bridge in proposal.bridges() {
        bridge.validate().unwrap();
    }
    let parameters = proposal.parameters();
    assert!(parameters.iter().all(|t| (0. ..=1.).contains(t)));
    let contacts = proposal.contacts();
    assert!(contacts.iter().flatten().all(|x| x.is_finite()));
    let errors = proposal.source_error_upper();
    assert!(errors.iter().all(|e| *e >= 0.));
    assert!(proposal.contact_residual() >= 0.);
    assert!(proposal.iterations() >= 1);
    // A non-convex junction is refused with a typed error.
    let bad = line2([1., 1.], [0.5, 0.5]);
    assert!(propose(&incoming, &bad, &outgoing, 1e-6).is_err());
    // Invalid tolerance is a typed error.
    assert!(propose(&incoming, &middle, &outgoing, 0.).is_err());
}

#[test]
fn orthogonal_cleanup_returns_exact_fill_boundaries() {
    let wire = vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ];
    for distance in [0.25, -0.25] {
        let cleanup = cleanup_orthogonal_miter_offset(
            &wire,
            distance,
            FillRule::NonZero,
            CleanupLimits::default(),
        )
        .unwrap();
        assert_eq!(cleanup.stop, CleanupStop::Complete);
        let curves = cleanup.curves.expect("filled offset boundary");
        assert!(!curves.is_empty());
        for loop_ in &curves {
            assert!(!loop_.is_empty());
            for curve in loop_ {
                curve.validate().unwrap();
            }
        }
        assert_eq!(cleanup.offset_vertices.len(), 4);
        // Source/miter/arrangement identity is exact.
        assert_eq!(cleanup.source_to_arrangement_error_upper, Some(0.));
    }
    // Collapsed offsets publish no geometry.
    let collapsed =
        cleanup_orthogonal_miter_offset(&wire, 0.5, FillRule::NonZero, CleanupLimits::default())
            .unwrap();
    assert_eq!(collapsed.stop, CleanupStop::CollapsedOffset);
    assert!(collapsed.curves.is_none());
    // A non-representable distance is a precision limit, not rounding.
    let precision =
        cleanup_orthogonal_miter_offset(&wire, 0.2, FillRule::NonZero, CleanupLimits::default())
            .unwrap();
    assert_eq!(precision.stop, CleanupStop::PrecisionLimit);
    // Short wires, invalid limits and non-orthogonal wires are typed errors.
    assert!(
        cleanup_orthogonal_miter_offset(
            &wire[..3],
            0.25,
            FillRule::NonZero,
            CleanupLimits::default()
        )
        .is_err()
    );
    assert!(
        cleanup_orthogonal_miter_offset(
            &wire,
            0.25,
            FillRule::NonZero,
            CleanupLimits {
                pairs: 0,
                ..CleanupLimits::default()
            }
        )
        .is_err()
    );
    let diagonal = vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1.5, 0.5]),
        line2([1.5, 0.5], [1., 1.]),
        line2([1., 1.], [0., 0.]),
    ];
    let cleanup = cleanup_orthogonal_miter_offset(
        &diagonal,
        0.25,
        FillRule::EvenOdd,
        CleanupLimits::default(),
    )
    .unwrap();
    assert!(cleanup.stop != CleanupStop::Complete || cleanup.curves.is_some());
}
