//! Excessively redundant contracts for circle-arc/radial-segment inclusive
//! certificates and complete helical thread patch certification.

use nurbs_core::construct::curves::primitives::{
    certify_circle_arc_radians, certify_radial_segment_radians,
};
use nurbs_core::construct::curves::thread::{
    Hand, Kind, Spec, certify_patches, patches, patches_certified,
};
use nurbs_core::curve::Curve;

fn quarter_arc() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![1., 0.], vec![1., 1.], vec![0., 1.]],
        weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn radial_segment() -> Curve {
    let angle = std::f64::consts::PI / 4.;
    let (s, c) = angle.sin_cos();
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.5 * c, 0.5 * s, 0.], vec![c, s, 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn inclusive_arc_certificates_bound_the_rounding() {
    let arc = quarter_arc();
    let certificate =
        certify_circle_arc_radians(&arc, [0., 0., 0.], [1., 1.], [0., 0.01], [1.56, 1.57]).unwrap();
    assert!(certificate.error_upper >= 0.);
    assert!(certificate.homogeneous_difference_upper >= 0.);
    assert!(certificate.weight_difference_upper >= 0.);
    assert!(certificate.rounding_included);
    assert!(certificate.error_upper <= 0.1);
    // Radial segment certificate bounds the linear interpolation.
    let segment = radial_segment();
    let certificate =
        certify_radial_segment_radians(&segment, [0., 0., 0.], [0.4, 0.6], [0.9, 1.1], [0.7, 0.8])
            .unwrap();
    assert!(certificate.error_upper <= 0.5);
    assert!(certificate.rounding_included);
    // Validation contracts.
    assert!(
        certify_circle_arc_radians(&arc, [0., 0., 0.], [0., 1.], [0., 0.1], [1.5, 1.6]).is_err()
    );
    assert!(
        certify_circle_arc_radians(&arc, [0., 0., 0.], [1., 1.], [1.6, 0.], [1.6, 1.7]).is_err()
    );
    assert!(
        certify_radial_segment_radians(&segment, [0., 0., 0.], [-1., 1.], [0.9, 1.1], [0.7, 0.8],)
            .is_err()
    );
}

#[test]
fn complete_thread_patch_census_is_certified() {
    let spec = Spec {
        diameter: 6.,
        pitch: 1.,
        clearance: 0.05,
        starts: 1,
        turns: 1,
        kind: Kind::External,
        hand: Hand::Right,
        error_budget: 1e-3,
    };
    let source = patches(spec).unwrap();
    assert_eq!(source.patches.len(), 20);
    for patch in &source.patches {
        patch.surface.validate().unwrap();
    }
    let certificate = certify_patches(spec, &source, 100).unwrap();
    assert!(certificate.error_upper >= 0.);
    assert_eq!(certificate.patches, 20);
    assert!(certificate.root_radius[0] <= certificate.root_radius[1]);
    assert!(certificate.crest_radius[0] <= certificate.crest_radius[1]);
    assert!(certificate.lead[0] <= certificate.lead[1]);
    assert!(certificate.root_radius[1] < certificate.crest_radius[0]);
    assert!(certificate.rounding_included);
    // The convenience constructor returns the same certified census.
    let (patches_cert, certificate) = patches_certified(spec, 100).unwrap();
    assert_eq!(patches_cert.patches.len(), certificate.patches);
    // Invalid thread specifications are typed errors.
    assert!(
        patches(Spec {
            diameter: 0.,
            ..spec
        })
        .is_err()
    );
    assert!(patches(Spec { starts: 0, ..spec }).is_err());
    assert!(patches(Spec { turns: 17, ..spec }).is_err());
    assert!(certify_patches(spec, &source, 10).is_err());
    // An internal thread keeps the same census with the opposite clearance sign.
    let internal = patches(Spec {
        kind: Kind::Internal,
        hand: Hand::Left,
        ..spec
    })
    .unwrap();
    assert_eq!(internal.patches.len(), 20);
    let certificate = certify_patches(
        Spec {
            kind: Kind::Internal,
            hand: Hand::Left,
            ..spec
        },
        &internal,
        100,
    )
    .unwrap();
    assert!(certificate.error_upper >= 0.);
}
