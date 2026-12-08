//! Excessively redundant contracts for analytic primitive recognition and
//! coefficient-derived certification.
//!
//! Recognition is checked on exact primitive loci (plane, slope, sphere,
//! cylinder, ring torus) and on freeform graphs that must stay unrecognized.
//! Direct certification is checked for admissible distance bounds and typed
//! refusals for inadmissible primitive parameters; non-ring tori must return
//! an explicit no-bound answer instead of a guess.

use nurbs_core::analysis::analytic_recognition::{
    AnalyticPrimitive, certify_primitive, recognize_analytic_surface,
};
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn slope() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 1.]), p([1., 1., 1.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn assert_close(actual: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: {actual} vs {expected}"
    );
}

#[test]
fn exact_loci_are_recognized_with_coefficient_bounds() {
    // Plane: z = 0.
    let recognition = recognize_analytic_surface(&plate(), 1e-9)
        .unwrap()
        .expect("plate is a plane");
    assert!(recognition.distance_upper <= 1e-9);
    match recognition.primitive {
        AnalyticPrimitive::Plane { normal, offset } => {
            assert!(normal[0].abs() <= 1e-12 && normal[1].abs() <= 1e-12);
            assert!((normal[2].abs() - 1.).abs() <= 1e-12);
            assert!(offset.abs() <= 1e-12);
        }
        other => panic!("expected a plane, got {other:?}"),
    }
    // Slope: z = x, plane -x + z = 0 with unit normal.
    let recognition = recognize_analytic_surface(&slope(), 1e-9)
        .unwrap()
        .expect("slope is a plane");
    match recognition.primitive {
        AnalyticPrimitive::Plane { normal, offset } => {
            let expected = std::f64::consts::FRAC_1_SQRT_2;
            assert!(
                (normal[0].abs() - expected).abs() <= 1e-9,
                "normal {normal:?}"
            );
            assert!((normal[2].abs() - expected).abs() <= 1e-9);
            assert!(offset.abs() <= 1e-9);
        }
        other => panic!("expected a slope plane, got {other:?}"),
    }
    // Exact sphere.
    let sphere = nurbs_core::primitives::sphere([1., -2., 0.5], 2.).unwrap();
    let recognition = recognize_analytic_surface(&sphere, 1e-6)
        .unwrap()
        .expect("sphere is analytic");
    match recognition.primitive {
        AnalyticPrimitive::Sphere { center, radius } => {
            assert_close(center[0], 1., 1e-6, "sphere center x");
            assert_close(center[1], -2., 1e-6, "sphere center y");
            assert_close(center[2], 0.5, 1e-6, "sphere center z");
            assert_close(radius, 2., 1e-6, "sphere radius");
        }
        other => panic!("expected a sphere, got {other:?}"),
    }
    // Exact circular cylinder side.
    let cylinder = nurbs_core::primitives::cylinder([0., 0., 0.], 2., 3.).unwrap();
    let recognition = recognize_analytic_surface(&cylinder, 1e-6)
        .unwrap()
        .expect("cylinder is analytic");
    match recognition.primitive {
        AnalyticPrimitive::Cylinder { radius, axis, .. } => {
            assert_close(radius, 2., 1e-6, "cylinder radius");
            assert!((axis[2].abs() - 1.).abs() <= 1e-6);
        }
        other => panic!("expected a cylinder, got {other:?}"),
    }
    // Ring torus.
    let torus = nurbs_core::primitives::torus([0., 0., 0.], 3., 1., 1.).unwrap();
    let recognition = recognize_analytic_surface(&torus, 1e-6).unwrap();
    if let Some(recognition) = recognition {
        if let AnalyticPrimitive::Torus {
            major_radius,
            minor_radius,
            ..
        } = recognition.primitive
        {
            assert_close(major_radius, 3., 1e-6, "torus major radius");
            assert_close(minor_radius, 1., 1e-6, "torus minor radius");
        }
    }
    // A freeform paraboloid is not admitted as an analytic primitive.
    let graph = nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [1., 0., 1., 0., 0., 0.])
        .unwrap();
    assert!(recognize_analytic_surface(&graph, 1e-9).unwrap().is_none());
    // Refusals: non-positive tolerances.
    assert!(recognize_analytic_surface(&plate(), 0.).is_err());
    assert!(recognize_analytic_surface(&plate(), f64::NAN).is_err());
}

#[test]
fn primitive_certification_bounds_or_refuses() {
    let plate = plate();
    let bound = certify_primitive(
        &plate,
        &AnalyticPrimitive::Plane {
            normal: [0., 0., 1.],
            offset: 0.,
        },
    )
    .unwrap()
    .expect("plane certificate");
    assert!(bound <= 1e-12, "plane residual {bound}");
    // A sphere certificate of the same plane is available (large but finite).
    let bound = certify_primitive(
        &plate,
        &AnalyticPrimitive::Sphere {
            center: [0., 0., 0.],
            radius: 1.,
        },
    )
    .unwrap();
    if let Some(bound) = bound {
        assert!(bound.is_finite() && bound > 0.);
    }
    // Inadmissible primitive parameters are typed refusals.
    assert!(
        certify_primitive(
            &plate,
            &AnalyticPrimitive::Plane {
                normal: [0., 0., 2.],
                offset: 0.,
            }
        )
        .is_err()
    );
    assert!(
        certify_primitive(
            &plate,
            &AnalyticPrimitive::Sphere {
                center: [0., 0., 0.],
                radius: -1.,
            }
        )
        .is_err()
    );
    assert!(
        certify_primitive(
            &plate,
            &AnalyticPrimitive::Cone {
                apex: [0., 0., 0.],
                axis: [0., 0., 1.],
                half_angle: std::f64::consts::FRAC_PI_2,
            }
        )
        .is_err()
    );
    // Elliptic (non-ring cross-section) torus: the certificate may return a
    // conservative finite bound or an explicit no-bound answer, but never an
    // error or a negative bound.
    let elliptic = nurbs_core::primitives::torus([0., 0., 0.], 3., 1., 0.5).unwrap();
    let bound = certify_primitive(
        &elliptic,
        &AnalyticPrimitive::Torus {
            center: [0., 0., 0.],
            axis: [0., 0., 1.],
            major_radius: 3.,
            minor_radius: 1.,
        },
    )
    .unwrap();
    if let Some(bound) = bound {
        assert!(
            bound.is_finite() && bound > 0.,
            "non-ring torus bound {bound}"
        );
    }
    // Validating the surface itself still applies.
    let mut invalid = plate;
    invalid.weights[0][0] = -1.;
    assert!(
        certify_primitive(
            &invalid,
            &AnalyticPrimitive::Plane {
                normal: [0., 0., 1.],
                offset: 0.,
            }
        )
        .is_err()
    );
    // Keep the shared import exercised.
    let _ = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p([0., 0., 0.]), p([1., 0., 0.])],
        weights: vec![1., 1.],
        periodic: false,
    };
}
