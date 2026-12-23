//! Excessively redundant contracts for the geometry surface constructions,
//! box bounds aggregation and exact UV point identity.
//!
//! The constructions are checked against their defining laws: a loft or ruled
//! surface between two sections must reproduce each section on its own V end and
//! interpolate linearly between them, an extrusion must be the exact translation
//! of its profile, a revolution must keep the profile radius and the requested
//! angular sweep, and a translation sweep must add the path displacement. The
//! bounds union is checked as a set operation, and the exact UV point identity is
//! checked on equal/different/unrepresentable inputs.

use nurbs_geometry::bounds::{self, Bounds};
use nurbs_geometry::curve::{Curve, line};
use nurbs_geometry::curve_point_identity::verify;
use nurbs_geometry::surface::{
    Surface, extrude, loft, loft_aligned, revolve, ruled_surface, sweep,
};

fn assert_point_close<A: AsRef<[f64]>, B: AsRef<[f64]>>(
    actual: A,
    expected: B,
    tolerance: f64,
    what: &str,
) {
    let (actual, expected) = (actual.as_ref(), expected.as_ref());
    assert_eq!(actual.len(), expected.len(), "{what}: dimension");
    for axis in 0..actual.len() {
        assert!(
            (actual[axis] - expected[axis]).abs() <= tolerance,
            "{what}: axis {axis} expected {} got {}",
            expected[axis],
            actual[axis]
        );
    }
}

fn constrained_line(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = line(a.to_vec(), b.to_vec());
    curve.validate().unwrap();
    curve
}

fn domains(surface: &Surface) -> ([f64; 2], [f64; 2]) {
    (
        [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ],
        [
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.control_points[0].len()],
        ],
    )
}

fn evaluate(surface: &Surface, u: f64, v: f64) -> [f64; 3] {
    surface.evaluate(u, v).unwrap().point
}

#[test]
fn loft_and_ruled_surfaces_interpolate_their_sections() {
    let first = constrained_line([0., 0., 0.], [1., 0., 0.]);
    let second = constrained_line([0., 0., 1.], [1., 0., 1.]);
    let lofted = loft(&[first.clone(), second.clone()]).unwrap();
    lofted.validate().unwrap();
    assert_eq!(lofted.degree_u, 1);
    assert_eq!(lofted.degree_v, 1);
    assert_eq!(lofted.knots_u, first.knots);
    assert_eq!(lofted.knots_v, vec![0., 0., 1., 1.]);
    for i in 0..=4 {
        let u = i as f64 / 4.;
        for j in 0..=4 {
            let v = j as f64 / 4.;
            let expected = [
                (1. - v) * first.evaluate(u).unwrap().point[0]
                    + v * second.evaluate(u).unwrap().point[0],
                (1. - v) * first.evaluate(u).unwrap().point[1]
                    + v * second.evaluate(u).unwrap().point[1],
                (1. - v) * first.evaluate(u).unwrap().point[2]
                    + v * second.evaluate(u).unwrap().point[2],
            ];
            assert_point_close(
                evaluate(&lofted, u, v),
                expected,
                1e-13,
                "loft interpolation",
            );
        }
    }
    // A ruled surface between compatible sections is the same bilinear loft.
    let ruled = ruled_surface(&first, &second).unwrap();
    for i in 0..=4 {
        let u = i as f64 / 4.;
        for j in 0..=4 {
            let v = j as f64 / 4.;
            assert_point_close(
                evaluate(&ruled, u, v),
                evaluate(&lofted, u, v),
                1e-13,
                "ruled surface",
            );
        }
    }
    // The associated constructor agrees with the free function.
    let associated = Surface::ruled_surface(&first, &second).unwrap();
    assert_eq!(associated.control_points, ruled.control_points);
    // V end sections are the source curves themselves.
    for i in 0..=4 {
        let u = i as f64 / 4.;
        assert_point_close(
            evaluate(&ruled, u, 0.),
            first.evaluate(u).unwrap().point,
            1e-13,
            "ruled v=0 section",
        );
        assert_point_close(
            evaluate(&ruled, u, 1.),
            second.evaluate(u).unwrap().point,
            1e-13,
            "ruled v=1 section",
        );
    }
    // Refusals: section count and compatibility.
    assert!(loft(std::slice::from_ref(&first)).is_err());
    let other_degree = constrained_line([0., 0., 2.], [1., 1., 2.])
        .elevate(2)
        .unwrap();
    assert!(loft(&[first.clone(), other_degree.clone()]).is_err());
    let planar = {
        let curve = Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: vec![vec![0., 0.], vec![1., 1.]],
            weights: vec![1., 1.],
            periodic: false,
        };
        curve.validate().unwrap();
        curve
    };
    assert!(loft(&[first.clone(), planar.clone()]).is_err());
    assert!(loft_aligned(&[first.clone(), planar]).is_err());
}

#[test]
fn loft_aligned_normalizes_domains_and_degrees() {
    // The two sections share the same geometric line but use different domains.
    let short = {
        let curve = Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: vec![vec![0., 0., 0.], vec![1., 0., 0.]],
            weights: vec![1., 1.],
            periodic: false,
        };
        curve.validate().unwrap();
        curve
    };
    let long = {
        let curve = Curve {
            degree: 1,
            knots: vec![0., 0., 2., 2.],
            control_points: vec![vec![0., 0., 1.], vec![2., 0., 1.]],
            weights: vec![1., 1.],
            periodic: false,
        };
        curve.validate().unwrap();
        curve
    };
    let aligned = loft_aligned(&[short.clone(), long.clone()]).unwrap();
    aligned.validate().unwrap();
    // Both normalized sections project their full domain onto [0, 1].
    assert_point_close(
        evaluate(&aligned, 0., 0.),
        [0., 0., 0.],
        1e-13,
        "aligned start",
    );
    assert_point_close(
        evaluate(&aligned, 1., 0.),
        [1., 0., 0.],
        1e-13,
        "aligned c0 end",
    );
    assert_point_close(
        evaluate(&aligned, 0., 1.),
        [0., 0., 1.],
        1e-13,
        "aligned c1 start",
    );
    assert_point_close(
        evaluate(&aligned, 1., 1.),
        [2., 0., 1.],
        1e-13,
        "aligned c1 end",
    );
    assert_point_close(
        evaluate(&aligned, 0.5, 0.5),
        [0.75, 0., 0.5],
        1e-13,
        "aligned midpoint",
    );
    // A degree mismatch is resolved by exact degree elevation.
    let quadratic_line = short.elevate(2).unwrap();
    let mixed = loft_aligned(&[short.clone(), quadratic_line]).unwrap();
    mixed.validate().unwrap();
    for i in 0..=4 {
        let u = i as f64 / 4.;
        assert_point_close(
            evaluate(&mixed, u, 0.),
            short.evaluate(u).unwrap().point,
            1e-13,
            "mixed degree c0",
        );
        assert_point_close(
            evaluate(&mixed, u, 1.),
            short.evaluate(u).unwrap().point,
            1e-13,
            "mixed degree c1",
        );
    }
}

#[test]
fn extrusion_is_the_exact_translation_of_the_profile() {
    let profile = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 2., 0.], vec![2., 0., 0.]],
        weights: vec![1., 0.5, 1.],
        periodic: false,
    };
    profile.validate().unwrap();
    let translation = [1., -2., 3.];
    let extruded = extrude(&profile, translation).unwrap();
    extruded.validate().unwrap();
    let (du, dv) = domains(&extruded);
    for i in 0..=4 {
        let u = du[0] + (du[1] - du[0]) * i as f64 / 4.;
        let base = profile.evaluate(u).unwrap().point;
        for j in 0..=4 {
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 4.;
            let expected = [
                base[0] + v * translation[0],
                base[1] + v * translation[1],
                base[2] + v * translation[2],
            ];
            assert_point_close(
                evaluate(&extruded, u, v),
                expected,
                1e-12,
                "extrusion translation",
            );
        }
    }
    // Refusals: zero/non-finite vectors and 2D profiles.
    assert!(extrude(&profile, [0., 0., 0.]).is_err());
    assert!(extrude(&profile, [f64::NAN, 0., 0.]).is_err());
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(extrude(&planar, [0., 0., 1.]).is_err());
}

#[test]
fn revolution_keeps_the_profile_radius_and_angular_sweep() {
    // A vertical profile at radius two revolves into a cylinder side.
    let profile = constrained_line([2., 0., 0.], [2., 0., 3.]);
    let full = revolve(&profile, [0., 0., 0.], [0., 0., 1.], 360.).unwrap();
    full.validate().unwrap();
    let (du, dv) = domains(&full);
    for i in 0..=4 {
        let u = du[0] + (du[1] - du[0]) * i as f64 / 4.;
        for j in 0..=4 {
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 4.;
            let point = evaluate(&full, u, v);
            let radial = (point[0] * point[0] + point[1] * point[1]).sqrt();
            assert!((radial - 2.).abs() <= 1e-12, "revolved radius {radial}");
        }
    }
    // A quarter turn stays inside the authored angular sector.
    let quarter = revolve(&profile, [0., 0., 0.], [0., 0., 1.], 90.).unwrap();
    quarter.validate().unwrap();
    let (du, dv) = domains(&quarter);
    for i in 0..=4 {
        let u = du[0] + (du[1] - du[0]) * i as f64 / 4.;
        for j in 0..=4 {
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 4.;
            let point = evaluate(&quarter, u, v);
            let angle = point[1].atan2(point[0]).to_degrees();
            assert!(
                (-1e-9..=90. + 1e-9).contains(&angle),
                "quarter-turn angle {angle} outside [0, 90]"
            );
        }
    }
    // Refusals: invalid angles, axis and dimensional input.
    assert!(revolve(&profile, [0., 0., 0.], [0., 0., 1.], 0.).is_err());
    assert!(revolve(&profile, [0., 0., 0.], [0., 0., 1.], 360.1).is_err());
    assert!(revolve(&profile, [0., 0., 0.], [0., 0., 0.], 90.).is_err());
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![1., 0.], vec![2., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(revolve(&planar, [0., 0., 0.], [0., 0., 1.], 90.).is_err());
}

#[test]
fn sweep_adds_the_path_displacement_to_the_profile() {
    let profile = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 2., 0.], vec![2., 0., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    profile.validate().unwrap();
    let path = constrained_line([0., 0., 0.], [0., 0., 5.]);
    let swept = sweep(&profile, &path).unwrap();
    swept.validate().unwrap();
    let (du, dv) = domains(&swept);
    for i in 0..=4 {
        let u = du[0] + (du[1] - du[0]) * i as f64 / 4.;
        let base = profile.evaluate(u).unwrap().point;
        for j in 0..=4 {
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 4.;
            let displaced = path.evaluate(v).unwrap().point;
            let expected = [
                base[0] + displaced[0],
                base[1] + displaced[1],
                base[2] + displaced[2],
            ];
            assert_point_close(
                evaluate(&swept, u, v),
                expected,
                1e-12,
                "sweep displacement",
            );
        }
    }
    // Refusals: 2D inputs and degree resources.
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(sweep(&planar, &path).is_err());
    assert!(sweep(&profile, &planar).is_err());
}

#[test]
fn bounds_union_aggregates_and_validates_boxes() {
    let a = Bounds {
        min: vec![-1., 0.],
        max: vec![1., 2.],
    };
    let b = Bounds {
        min: vec![0., -3.],
        max: vec![2., 0.],
    };
    let union = bounds::union(&[a.clone(), b.clone()]).unwrap();
    assert_eq!(union.min, vec![-1., -3.]);
    assert_eq!(union.max, vec![2., 2.]);
    // A single box and a degenerate box are valid inputs.
    assert_eq!(bounds::union(std::slice::from_ref(&a)).unwrap(), a);
    let point = Bounds {
        min: vec![1., 1., 1.],
        max: vec![1., 1., 1.],
    };
    assert_eq!(bounds::union(std::slice::from_ref(&point)).unwrap(), point);
    // 3D boxes aggregate axis by axis.
    let union = bounds::union(&[
        Bounds {
            min: vec![-1., 2., 0.],
            max: vec![0., 3., 1.],
        },
        Bounds {
            min: vec![0.5, 1.5, -2.],
            max: vec![2., 2.5, 0.5],
        },
    ])
    .unwrap();
    assert_eq!(union.min, vec![-1., 1.5, -2.]);
    assert_eq!(union.max, vec![2., 3., 1.]);
    // Refusals: empty, mixed dimensions, non-finite, reversed and over-budget.
    assert!(bounds::union(&[]).is_err());
    assert!(bounds::union(&[a.clone(), point.clone()]).is_err());
    assert!(
        bounds::union(&[Bounds {
            min: vec![f64::NAN, 0.],
            max: vec![1., 1.],
        }])
        .is_err()
    );
    assert!(
        bounds::union(&[Bounds {
            min: vec![1., 0.],
            max: vec![0., 1.],
        }])
        .is_err()
    );
    let too_many = vec![a; 2049];
    assert!(bounds::union(&too_many).is_err());
}

#[test]
fn exact_uv_point_identity_recognizes_equal_definitions() {
    let first = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    first.validate().unwrap();
    let second = first.clone();
    let decision = verify([&first, &second], [0.3, 0.3], cad_predicates::MAX_WORK)
        .unwrap()
        .expect("equal definitions must produce a decision");
    assert!(matches!(
        decision.outcome,
        cad_predicates::BezierIdentity::Equal
    ));
    assert!(decision.work_used > 0);
    // Different parameters on the same curve are not the same point.
    let different = verify([&first, &second], [0.3, 0.7], cad_predicates::MAX_WORK).unwrap();
    if let Some(decision) = different {
        assert!(!matches!(
            decision.outcome,
            cad_predicates::BezierIdentity::Equal
        ));
    }
    // Different curve geometry is not equal at the same parameter.
    let shifted = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 1.], vec![1., 2.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    shifted.validate().unwrap();
    let decision = verify([&first, &shifted], [0.4, 0.4], cad_predicates::MAX_WORK).unwrap();
    if let Some(decision) = decision {
        assert!(!matches!(
            decision.outcome,
            cad_predicates::BezierIdentity::Equal
        ));
    }
    // Rational curves with a non-unit weight are still comparable.
    let rational = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 2.],
        periodic: false,
    };
    let _ = verify([&rational, &rational], [0.5, 0.5], cad_predicates::MAX_WORK).unwrap();
    // Refusals: 3D curves, non-finite parameters and over-budget work.
    let spatial = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(verify([&spatial, &spatial], [0.5, 0.5], cad_predicates::MAX_WORK).is_err());
    assert!(verify([&first, &first], [f64::NAN, 0.5], cad_predicates::MAX_WORK).is_err());
    assert!(verify([&first, &first], [0.5, 0.5], cad_predicates::MAX_WORK + 1).is_err());
    // Periodic storage is outside the exact UV comparison matrix.
    let periodic = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1., 2., 2.],
        control_points: vec![
            vec![0., 0.],
            vec![1., 1.],
            vec![2., 0.],
            vec![0., 0.],
            vec![1., 1.],
        ],
        weights: vec![1.; 5],
        periodic: true,
    };
    assert!(
        verify([&periodic, &periodic], [0.5, 0.5], cad_predicates::MAX_WORK)
            .unwrap()
            .is_none()
    );
}
