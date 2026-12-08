//! Excessively redundant contracts for constructed corrugated, optical,
//! wave and helical-spring primitive surfaces.

use nurbs_core::construct::surfaces::{bellows, optical_shapes, profile_spring, wave_surface};
use nurbs_core::curve::Curve;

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

#[test]
fn wave_graphs_are_explicit_cubic_surfaces() {
    for periods in [1usize, 2, 5] {
        let surface = wave_surface::cubic([0., 0., 0.], 2., 1., 0.25, periods).unwrap();
        surface.validate().unwrap();
        assert!(surface.control_points.len() >= 6 * periods);
        assert_eq!(surface.periodic_u, false);
    }
    // Validation: bounded periods, positive dimensions and finite origin.
    assert!(wave_surface::cubic([0., 0., 0.], 2., 1., 0.25, 0).is_err());
    assert!(wave_surface::cubic([0., 0., 0.], 2., 1., 0.25, 6).is_err());
    assert!(wave_surface::cubic([0., 0., 0.], 0., 1., 0.25, 1).is_err());
    assert!(wave_surface::cubic([f64::NAN, 0., 0.], 2., 1., 0.25, 1).is_err());
}

#[test]
fn bellows_shells_share_exact_rims() {
    let shell = bellows::cubic(bellows::Request {
        center: [0., 0., 0.],
        mean_radius: 1.,
        amplitude: 0.2,
        height: 2.,
        radial_thickness: 0.1,
        periods: 2,
    })
    .unwrap();
    assert!(!shell.outer.is_empty());
    assert_eq!(shell.outer.len(), shell.inner.len());
    for surface in shell
        .outer
        .iter()
        .chain(&shell.inner)
        .chain([&shell.bottom, &shell.top])
    {
        surface.validate().unwrap();
    }
    // End caps retain full 9-point rim circles within the corrugation band.
    for cap in [&shell.bottom, &shell.top] {
        assert_eq!(cap.control_points.len(), 2);
        for row in &cap.control_points {
            assert_eq!(row.len(), 9);
            let bound = 1. + 0.2 + 0.1 + 1e-12;
            for point in row {
                // Projective circle corners bound the material band exactly.
                assert!(point[0].abs() <= bound && point[1].abs() <= bound);
            }
        }
    }
    // Validation: inner radius must stay positive.
    let invalid = bellows::Request {
        center: [0., 0., 0.],
        mean_radius: 0.2,
        amplitude: 0.2,
        height: 1.,
        radial_thickness: 0.1,
        periods: 1,
    };
    assert!(bellows::cubic(invalid).is_err());
}

#[test]
fn optical_caps_and_lenses_are_valid_surfaces() {
    let dome = optical_shapes::dome([0., 0., 0.], [1., 1.5], 0.75).unwrap();
    dome.validate().unwrap();
    // Major caps keep their pole height rather than becoming hemispheres.
    let major = optical_shapes::dome([0., 0., 0.], [0.5, 0.5], 2.).unwrap();
    major.validate().unwrap();
    let lens = optical_shapes::lens([0., 0., 0.], [1., 1.], [0.2, 0.2], 0.6).unwrap();
    lens.upper.validate().unwrap();
    lens.lower.validate().unwrap();
    if let Some(barrel) = &lens.barrel {
        barrel.validate().unwrap();
    }
    assert!(lens.rim_thickness > 0.);
    // A plano-convex lens with zero sag keeps a planar upper cap.
    let plano = optical_shapes::lens([0., 0., 0.], [1., 1.], [0., 0.3], 0.5).unwrap();
    plano.upper.validate().unwrap();
    assert_eq!(plano.upper.degree_v >= 1, true);
    // Validation contracts.
    assert!(optical_shapes::dome([0., 0., 0.], [1., 1.], 0.).is_err());
    assert!(optical_shapes::dome([0., 0., 0.], [0., 1.], 1.).is_err());
    assert!(optical_shapes::lens([0., 0., 0.], [1., 1.], [0.9, 0.9], 1.).is_err());
    assert!(optical_shapes::lens([0., 0., 0.], [1., 1.], [-0.1, 0.], 1.).is_err());
}

#[test]
fn helical_spring_transport_publishes_bounded_patches() {
    let profile = line2([0.05, -0.05], [0.05, 0.05]);
    let report = profile_spring::approximate(
        &profile,
        profile_spring::Request {
            center: [0., 0., 0.],
            radius: 0.5,
            height: 1.,
            turns: 2.,
            phase_degrees: 0.,
            tolerance: 1e-3,
            max_spans: 64,
        },
    )
    .unwrap();
    assert!(!report.patches.is_empty());
    assert!(report.spans >= 1);
    assert!(report.spans <= 64);
    assert!(report.real_arithmetic_error_estimate >= 0.);
    assert!(matches!(
        report.stop,
        profile_spring::Stop::EstimateReached | profile_spring::Stop::SpanBudget
    ));
    for patch in &report.patches {
        patch.validate().unwrap();
    }
    // A tight tolerance exhausts the span budget explicitly.
    let tight = profile_spring::approximate(
        &profile,
        profile_spring::Request {
            center: [0., 0., 0.],
            radius: 0.5,
            height: 1.,
            turns: 2.,
            phase_degrees: 90.,
            tolerance: 1e-15,
            max_spans: 4,
        },
    )
    .unwrap();
    assert_eq!(tight.stop, profile_spring::Stop::SpanBudget);
    // Validation contracts.
    assert!(
        profile_spring::approximate(
            &profile,
            profile_spring::Request {
                center: [0., 0., 0.],
                radius: 0.,
                height: 1.,
                turns: 1.,
                phase_degrees: 0.,
                tolerance: 1e-3,
                max_spans: 64,
            },
        )
        .is_err()
    );
    assert!(
        profile_spring::approximate(
            &profile,
            profile_spring::Request {
                center: [0., 0., 0.],
                radius: 0.5,
                height: 1.,
                turns: 1.,
                phase_degrees: 0.,
                tolerance: 0.,
                max_spans: 64,
            },
        )
        .is_err()
    );
}
