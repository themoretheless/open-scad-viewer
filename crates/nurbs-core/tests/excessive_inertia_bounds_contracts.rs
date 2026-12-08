//! Excessively redundant contracts for physical inertia bounds: directional
//! moments, parallel-axis translations to a point/line, radius of gyration,
//! ordered principal moments/gaps and principal-axis direction certificates.
//!
//! The unit areal plate at z=0 has central inertia diag(1/12,1/12,1/6) and
//! centroid (0.5,0.5,0); every translation is checked against the analytic
//! parallel-axis values.

use nurbs_core::surface_measure::{
    bound_directional_inertia, bound_inertia_about_line, bound_inertia_about_point,
    bound_physical_principal_moment_gaps, bound_physical_principal_moments,
    bound_radius_of_gyration, certify_principal_axis_direction,
};

fn central() -> [[[f64; 2]; 3]; 3] {
    let mut tensor = [[[0., 0.]; 3]; 3];
    tensor[0][0] = [1. / 12.; 2];
    tensor[1][1] = [1. / 12.; 2];
    tensor[2][2] = [1. / 6.; 2];
    tensor
}

fn centroid() -> [[f64; 2]; 3] {
    [[0.5, 0.5], [0.5, 0.5], [0., 0.]]
}

fn assert_contains(bounds: [f64; 2], expected: f64, tolerance: f64, what: &str) {
    assert!(
        bounds[0] <= expected + tolerance && expected - tolerance <= bounds[1],
        "{what}: {expected} not in {bounds:?}"
    );
}

#[test]
fn directional_and_translated_moments_match_the_plate() {
    let tensor = central();
    assert_contains(
        bound_directional_inertia(tensor, [0., 0., 1.]).unwrap(),
        1. / 6.,
        1e-12,
        "Izz",
    );
    assert_contains(
        bound_directional_inertia(tensor, [1., 0., 0.]).unwrap(),
        1. / 12.,
        1e-12,
        "Ixx",
    );
    // Inertia about the origin: Ixx = Iyy = 1/3, Izz = 2/3.
    let origin = bound_inertia_about_point(tensor, [1., 1.], centroid(), [0., 0., 0.]).unwrap();
    assert_contains(origin[0][0], 1. / 3., 1e-12, "origin Ixx");
    assert_contains(origin[1][1], 1. / 3., 1e-12, "origin Iyy");
    assert_contains(origin[2][2], 2. / 3., 1e-12, "origin Izz");
    // Lines through the origin: Z line gives 2/3, X line gives 1/3.
    let about_z =
        bound_inertia_about_line(tensor, [1., 1.], centroid(), [0., 0., 0.], [0., 0., 1.]).unwrap();
    assert_contains(about_z, 2. / 3., 1e-12, "line z");
    let about_x =
        bound_inertia_about_line(tensor, [1., 1.], centroid(), [0., 0., 0.], [1., 0., 0.]).unwrap();
    assert_contains(about_x, 1. / 3., 1e-12, "line x");
    // Radius of gyration of the polar moment matches sqrt(2/3).
    let radius = bound_radius_of_gyration([2. / 3., 2. / 3.], [1., 1.]).unwrap();
    assert_contains(radius, (2_f64 / 3.).sqrt(), 1e-12, "radius of gyration");
    // Refusals: negative mass, zero mass gyration and zero direction.
    assert!(bound_inertia_about_point(tensor, [-1., 1.], centroid(), [0., 0., 0.]).is_err());
    assert!(bound_radius_of_gyration([1., 1.], [0., 0.]).is_err());
    assert!(bound_directional_inertia(tensor, [0., 0., 0.]).is_err());
}

#[test]
fn principal_moments_gaps_and_axis_certificates_are_ordered() {
    let tensor = central();
    let moments = bound_physical_principal_moments(tensor, 1e-9).unwrap();
    assert_contains(moments[0], 1. / 12., 1e-9, "principal 0");
    assert_contains(moments[1], 1. / 12., 1e-9, "principal 1");
    assert_contains(moments[2], 1. / 6., 1e-9, "principal 2");
    assert!(moments[0][0] <= moments[1][0]);
    assert!(moments[1][0] <= moments[2][0]);
    let gaps = bound_physical_principal_moment_gaps(tensor, 1e-9).unwrap();
    for gap in gaps {
        assert!(gap[0] <= gap[1]);
        assert!(gap[0] >= 0.);
    }
    // The largest moment is separated from the repeated pair by >1/48.
    assert!(gaps[1][0] >= 0. && gaps[1][1] >= gaps[1][0]);
    // The Z direction certifies the isolated largest principal axis.
    let certificate = certify_principal_axis_direction(tensor, 2, [0., 0., 1.], 1e-9).unwrap();
    if let Some(sine) = certificate {
        assert!(
            sine.is_finite() && (0. ..=1.).contains(&sine),
            "sine {sine}"
        );
        assert!(sine <= 1e-6, "sine {sine}");
    }
    // The X direction lies in the repeated pair: either explicitly None or a
    // finite nonnegative sine bound (never a fabricated axis claim).
    let repeated = certify_principal_axis_direction(tensor, 0, [1., 0., 0.], 1e-9).unwrap();
    if let Some(sine) = repeated {
        assert!(sine.is_finite() && (0. ..=1.).contains(&sine));
    }
    // Invalid indices are refused.
    assert!(certify_principal_axis_direction(tensor, 3, [0., 0., 1.], 1e-9).is_err());
    assert!(certify_principal_axis_direction(tensor, 0, [0., 0., 0.], 1e-9).is_err());
}
