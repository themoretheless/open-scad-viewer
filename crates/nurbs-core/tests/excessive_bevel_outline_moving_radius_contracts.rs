//! Excessively redundant contracts for the qualified bevel-outline chain and
//! the full original curve-pair distance law (moving radius).

use nurbs_core::core::curve::Curve;
use nurbs_core::involute::{BevelGearSpec, certify_bevel_outline, qualified_bevel_outline};
use nurbs_core::moving_radius::curves::qualify;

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

#[test]
fn qualified_bevel_outline_is_an_exact_closed_chain() {
    let spec = BevelGearSpec {
        teeth: 6,
        ..BevelGearSpec::default()
    };
    let outline = qualified_bevel_outline(spec, 0.2, 4, 64, 256).unwrap();
    assert!(!outline.curves().is_empty());
    assert_eq!(outline.source().specification().teeth, 6);
    for curve in outline.curves() {
        curve.validate().unwrap();
    }
    // The chain is exactly closed: each end meets the next start.
    let curves = outline.curves();
    for j in 0..curves.len() {
        assert_eq!(
            curves[j].control_points.last(),
            curves[(j + 1) % curves.len()].control_points.first()
        );
    }
    let certificate = outline.certificate();
    assert!(certificate.world_error_upper >= 0.);
    assert!(certificate.transition_error_upper >= 0.);
    assert_eq!(certificate.curves, curves.len());
    assert!(certificate.world_error_upper <= 0.2);
    outline.reverify().unwrap();
    // Independent certification over the same saved chain.
    let fresh = certify_bevel_outline(outline.source(), outline.curves()).unwrap();
    assert_eq!(fresh.curves, certificate.curves);
    assert_eq!(fresh.world_error_upper, certificate.world_error_upper);
    // A changed working-flank curve is refused.
    let mut tampered = outline.curves().to_vec();
    tampered[0].control_points[0][0] += 0.25;
    assert!(certify_bevel_outline(outline.source(), &tampered).is_err());
    // Budget and tolerance validation.
    assert!(qualified_bevel_outline(spec, 0., 4, 64, 256).is_err());
    assert!(qualified_bevel_outline(spec, 0.2, 4, 64, 1).is_err());
}

#[test]
fn moving_radius_distance_law_is_certified() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([0., 1., 0.], [1., 1., 0.]);
    let report = qualify([&first, &second], false, 1., 1e-3, 1_000, 1_000_000).unwrap();
    assert!(report.cells > 0);
    assert!(report.work > 0);
    let certificate = report.certificate.expect("matched distance certificate");
    assert_eq!(certificate.curves(), &[first.clone(), second.clone()]);
    assert!(!certificate.reverse());
    assert_eq!(certificate.requested(), 1.);
    assert!(certificate.error_upper() <= 1e-3);
    let residual = certificate.squared_residual();
    assert!(residual[0].is_finite() && residual[1].is_finite());
    let replay = certificate.reverify(1_000, 1_000_000).unwrap();
    assert!(replay.certificate.is_some());
    // A requested distance the pair cannot realise is refused explicitly.
    let unmatched = qualify([&first, &second], false, 2., 1e-3, 1_000, 1_000_000).unwrap();
    assert!(unmatched.certificate.is_none());
    assert!(!unmatched.reason.is_empty());
    // Invalid tolerances and budgets are typed errors.
    assert!(qualify([&first, &second], false, 1., 0., 1_000, 1_000_000).is_err());
    assert!(qualify([&first, &second], false, 1., 1e-3, 0, 1_000_000).is_err());
    assert!(qualify([&first, &second], false, 1., 1e-3, 1_000, 0).is_err());
    // Reversed traversal either certifies or refuses explicitly.
    let reversed = qualify([&first, &second], true, 1., 1e-3, 1_000, 1_000_000).unwrap();
    assert!(reversed.certificate.is_some() || !reversed.reason.is_empty());
}
