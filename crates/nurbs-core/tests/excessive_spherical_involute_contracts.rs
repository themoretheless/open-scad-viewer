//! Excessively redundant contracts for the spherical involute source and the
//! radial straight-bevel flank built on it, including independent certificates.

use nurbs_core::involute::{
    SphericalInvoluteSpec, approximate_spherical_involute, certify_straight_bevel_flank,
    qualified_straight_bevel_flank, straight_bevel_flank,
};

fn spec() -> SphericalInvoluteSpec {
    SphericalInvoluteSpec {
        base_cone_angle: 0.5,
        roll: [0., 1.],
    }
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[test]
fn spherical_involute_source_lies_on_the_unit_sphere() {
    let source = spec();
    for roll in [0., 0.25, 0.5, 1.] {
        let (position, derivative) = source.evaluate(roll).unwrap();
        let norm = dot(position, position).sqrt();
        assert!((norm - 1.).abs() <= 1e-12, "roll {roll}: |p| = {norm}");
        // The derivative is tangent to the sphere: p . p' = 0.
        assert!(dot(position, derivative).abs() <= 1e-12);
    }
    // Roll strictly inside the authored interval.
    assert!(source.evaluate(-0.1).is_err());
    assert!(source.evaluate(1.5).is_err());
    // Invalid base cones/roll intervals are refused by the spec itself.
    let bad = SphericalInvoluteSpec {
        base_cone_angle: 1.6,
        roll: [0., 1.],
    };
    assert!(bad.evaluate(0.5).is_err());
    let reversed = SphericalInvoluteSpec {
        base_cone_angle: 0.5,
        roll: [1., 0.],
    };
    assert!(reversed.evaluate(0.5).is_err());
}

#[test]
fn involute_approximation_and_bevel_flank_certify() {
    let source = spec();
    let approximation = approximate_spherical_involute(source, 10., 1e-3).unwrap();
    assert!(approximation.spans >= 1 && approximation.spans <= 85);
    assert_eq!(approximation.budget, 1e-3);
    assert!(approximation.real_arithmetic_error_estimate > 0.);
    assert!(approximation.real_arithmetic_error_estimate <= 1e-3);
    approximation.curve.validate().unwrap();
    assert_eq!(approximation.curve.degree, 3);
    // Endpoints match the source jets at the roll interval ends.
    for (parameter, roll) in [(0., 0.), (1., 1.)] {
        let (source_point, _) = source.evaluate(roll).unwrap();
        let stored = approximation.curve.evaluate(parameter).unwrap().point;
        for axis in 0..3 {
            assert!((stored[axis] - 10. * source_point[axis]).abs() <= 1e-9);
        }
    }
    // Build and certify the radial straight-bevel flank.
    let distances = [5., 10.];
    let flank = straight_bevel_flank(source, distances, 1e-3).unwrap();
    flank.surface.validate().unwrap();
    assert_eq!(flank.cone_distances, distances);
    assert_eq!(flank.outer_profile.spans, approximation.spans);
    assert!(flank.real_arithmetic_error_estimate > 0.);
    let certificate = certify_straight_bevel_flank(&flank.surface, source, distances).unwrap();
    assert!(certificate.error_upper.is_finite() && certificate.error_upper > 0.);
    assert!(certificate.radial_control_difference_upper.is_finite());
    // The qualified wrapper admits the flank to the requested tolerance.
    let qualified = qualified_straight_bevel_flank(source, distances, 0.1).unwrap();
    assert!(qualified.certificate().error_upper <= 0.1);
    qualified.reverify().unwrap();
    // Refusals: bad budgets, radii and cone ordering.
    assert!(approximate_spherical_involute(source, 0., 1e-3).is_err());
    assert!(approximate_spherical_involute(source, 10., 0.).is_err());
    assert!(straight_bevel_flank(source, [10., 5.], 1e-3).is_err());
    assert!(straight_bevel_flank(source, [0., 5.], 1e-3).is_err());
    assert!(qualified_straight_bevel_flank(source, distances, 0.).is_err());
}
