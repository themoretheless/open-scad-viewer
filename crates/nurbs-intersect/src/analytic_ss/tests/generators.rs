use super::*;
use AnalyticSsComponent as C;
const O: [f64; 3] = [0.; 3];
const X: [f64; 3] = [1., 0., 0.];
const Z: [f64; 3] = [0., 0., 1.];
fn cone(apex: [f64; 3], axis: [f64; 3]) -> FiniteCone {
    FiniteCone {
        apex,
        axis,
        radius: 5.,
        height: 5.,
    }
}
fn cylinder(origin: [f64; 3], direction: [f64; 3]) -> FiniteCylinder {
    FiniteCylinder {
        origin,
        direction,
        radius: 1.,
        height: [-5., 5.],
    }
}
fn check(report: &Report<C>, audit: impl Fn([f64; 3])) {
    verify_complete_report(report, false).unwrap();
    assert!(!report.components.is_empty() && !matches!(report.components[0], C::Empty));
    for c in &report.components {
        for i in 0..=48 {
            let t = f64::from(i) / 48.;
            audit(
                c.evaluate(t)
                    .unwrap_or_else(|e| panic!("{e:?} at {t} of {c:?}")),
            );
        }
    }
}
fn wall(p: [f64; 3], o: [f64; 3], axis: [f64; 3], bounds: [f64; 2], slope: f64, base: f64) {
    let d = sub(p, o);
    let axis = normalize(axis).unwrap();
    let h = dot(d, axis);
    let r = norm(cross(d, axis));
    assert!(
        h >= bounds[0] - 1e-9 && h <= bounds[1] + 1e-9 && (r - base - slope * h).abs() < 1e-9,
        "{p:?} r={r} z={h} {bounds:?} {axis:?}"
    );
}
fn conic(p: [f64; 3], c: FiniteCone) {
    wall(p, c.apex, c.axis, [0., c.height], c.radius / c.height, 0.);
}
fn round(p: [f64; 3], c: FiniteCylinder) {
    wall(p, c.origin, c.direction, c.height, 0., c.radius);
}
#[test]
fn through_cylinder_clipped_by_both_caps_and_ray_degree_drops() {
    let a = cone(O, Z);
    for b in [
        cylinder([0., 0., 2.], X),
        FiniteCylinder {
            height: [-0.5, 1.5],
            ..cylinder([0., 0.5, 2.], X)
        },
        cylinder([0., 0., 2.], [1., 0., 1.]),
        cylinder([0., 0., 1.], X),
    ] {
        let r = cone_cylinder(a, b, Options::default()).unwrap();
        check(&r, |p| {
            conic(p, a);
            round(p, b);
        });
    }
    let r = cone_cylinder(a, cylinder([0., 0., -1.], X), Options::default()).unwrap();
    assert!(matches!(
        r.components.as_slice(),
        [C::Point { point: O, .. }]
    ));
}
#[test]
fn axes_of_irrational_length_do_not_require_rounded_rotation_predicates() {
    let a = cone(O, [1., 0., 1.]);
    let b = cylinder([1., 0., 2.], [1., 2., 0.]);
    let r = cone_cylinder(a, b, Options::default()).unwrap();
    check(&r, |p| {
        conic(p, a);
        round(p, b);
    });
}
#[test]
fn shifted_cones_in_both_orders() {
    let a = cone(O, Z);
    for b in [
        cone([-2., 0., 1.], X),
        cone([-1., 0., 2.], X),
        cone([-1., 1., 2.], [2., 0., 1.]),
    ] {
        for (u, v) in [(a, b), (b, a)] {
            let r = cone_cone(u, v, Options::default()).unwrap();
            check(&r, |p| {
                conic(p, a);
                conic(p, b);
            });
        }
    }
}
#[test]
fn one_entire_shared_generator_is_clipped_without_division_by_zero() {
    let a = cone(O, Z);
    let b = cone([2., 0., 2.], X);
    for (u, v) in [(a, b), (b, a)] {
        let r = cone_cone(u, v, Options::default()).unwrap();
        check(&r, |p| {
            conic(p, a);
            conic(p, b);
        });
        assert!(r.components.iter().any(|c| matches!(
            c,
            C::TangentLine {
                multiplicity: 2,
                ..
            }
        )));
    }
    let b = cylinder([0., 1., 0.], [1., 0., 1.]);
    let r = cone_cylinder(a, b, Options::default()).unwrap();
    check(&r, |p| {
        conic(p, a);
        round(p, b);
    });
    assert!(r.components.iter().any(|c| matches!(c, C::Line { .. })));
    let a = FiniteCone {
        height: 4.,
        radius: 3.,
        ..a
    };
    let b = FiniteCylinder {
        radius: 5.,
        height: [1., 4.],
        ..cylinder([4., 0., -3.], [3., 0., 4.])
    };
    let r = cone_cylinder(a, b, Options::default()).unwrap();
    check(&r, |p| {
        conic(p, a);
        round(p, b);
    });
    assert!(r.components.iter().any(|c| matches!(
        c,
        C::TangentLine {
            multiplicity: 2,
            ..
        }
    )));
}
#[test]
fn finite_wall_exclusion_and_axis_budget() {
    let a = cone(O, Z);
    let b = cylinder([0., 0., 7.], X);
    let r = cone_cylinder(a, b, Options::default()).unwrap();
    assert!(matches!(r.components.as_slice(), [C::Empty]));
    let r = cone_cylinder(
        a,
        b,
        Options {
            max_boxes: 1,
            ..Options::default()
        },
    )
    .unwrap();
    verify_incomplete_refusal(&r).unwrap();
    assert_eq!(r.unresolved[0].reason, UnresolvedReason::BudgetExceeded);
}

#[test]
fn decimal_skew_cylinder_has_eight_bounded_charts_without_coefficient_exhaustion() {
    let a = cone(O, Z);
    let b = cylinder([0.3, 0.2, 2.], [1., 0.3, 0.]);
    let report = cone_cylinder(a, b, Options::default()).unwrap();
    assert_eq!(report.components.len(), 8);
    check(&report, |p| {
        conic(p, a);
        round(p, b);
    });
}
