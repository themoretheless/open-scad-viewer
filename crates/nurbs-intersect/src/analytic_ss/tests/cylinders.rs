use super::*;
use AnalyticSsComponent as C;

fn wall(origin: [f64; 3], direction: [f64; 3], radius: f64, height: [f64; 2]) -> FiniteCylinder {
    FiniteCylinder {
        origin,
        direction,
        radius,
        height,
    }
}
const Z: [f64; 3] = [0., 0., 1.];
fn check(a: FiniteCylinder, b: FiniteCylinder, r: &Report<C>) {
    verify_complete_report(r, false).unwrap();
    for part in &r.components {
        if matches!(part, C::Empty) {
            continue;
        }
        for k in 0..=80 {
            let t = f64::from(k) / 80.;
            let p = part.evaluate_at(t, 1. - t).unwrap();
            for c in [a, b] {
                let axis = normalize(c.direction).unwrap();
                let delta = sub(p, c.origin);
                let z = dot(axis, delta);
                let radial = norm(sub(delta, mul(axis, z)));
                assert!(
                    (radial - c.radius).abs() < 1e-10,
                    "{part:?}, {p:?}, {c:?}, r={radial}"
                );
                assert!(
                    z >= c.height[0] - 1e-10 && z <= c.height[1] + 1e-10,
                    "{part:?}, {p:?}, {c:?}, z={z}"
                );
            }
        }
    }
}
#[test]
fn parallel_shift_reversal_coincidence_and_shared_rims() {
    let a = wall([0., 0., 6.], Z, 2., [-1., 1.]);
    for (offset, dx) in [
        (5., 0.),
        (5., 1.),
        (5., 4.),
        (7., 0.),
        (7., 1.),
        (7., 4.),
        (12., 0.),
    ] {
        let b = wall([dx, 0., offset], [0., 0., -2.], 2., [0., 4.]);
        for (a, b) in [(a, b), (b, a)] {
            let r = cylinder_cylinder(a, b, Options::default()).unwrap();
            check(a, b, &r);
            match (offset, dx) {
                (5., 0.) => assert!(matches!(r.components.as_slice(), [C::Circle { .. }])),
                (5., 1.) => assert!(matches!(
                    r.components.as_slice(),
                    [C::Point { .. }, C::Point { .. }]
                )),
                (5., 4.) => assert!(matches!(
                    r.components.as_slice(),
                    [C::Point {
                        contact: Contact::Tangent { multiplicity: 2 },
                        ..
                    }]
                )),
                (7., 0.) => assert!(matches!(
                    r.components.as_slice(),
                    [C::CoincidentBand { .. }]
                )),
                (7., 1.) => assert!(matches!(
                    r.components.as_slice(),
                    [C::Line { .. }, C::Line { .. }]
                )),
                (7., 4.) => assert!(matches!(r.components.as_slice(), [C::TangentLine { .. }])),
                _ => assert!(matches!(r.components.as_slice(), [C::Empty])),
            }
        }
    }
}

#[test]
fn crossed_skew_clips_keep_only_real_roots_in_both_axial_intervals() {
    let a = wall([0.; 3], Z, 2., [-1.25, 1.75]);
    for (origin, b_axis, radius, heights) in [
        ([0.; 3], [3., 0., 4.], 1.5, [-1., 2.]),
        ([0., 0.5, 0.25], [1., 0., 1.], 2., [-0.2, 1.75]),
        ([0.25, -0.5, 0.5], [1., 2., -1.], 1.75, [-1.25, 1.75]),
        ([0., 2., 0.], [1., 0., 0.], 1., [-0.75, 0.75]),
    ] {
        let b = wall(origin, b_axis, radius, heights);
        let mut counts = vec![];
        for (u, v) in [(a, b), (b, a)] {
            let r = cylinder_cylinder(u, v, Options::default()).unwrap();
            check(u, v, &r);
            assert!(
                r.components
                    .iter()
                    .any(|c| matches!(c, C::CrossedCylinderArc(_))),
                "{u:?} {v:?} {r:?}"
            );
            counts.push(r.components.len());
        }
        assert_eq!(counts[0], counts[1]);
    }
}
#[test]
fn crossed_cylinders_budget_contact_and_full_steinmetz_locus() {
    let a = wall([0.; 3], Z, 1., [-2., 2.]);
    let b = wall([0.; 3], [1., 0., 0.], 1., [-2., 2.]);
    let r = cylinder_cylinder(a, b, Options::default()).unwrap();
    check(a, b, &r);
    assert_eq!(
        r.components
            .iter()
            .filter(|c| matches!(c, C::CrossedCylinderArc(_)))
            .count(),
        4
    );
    assert_eq!(
        r.components
            .iter()
            .filter(|c| matches!(
                c,
                C::Point {
                    contact: Contact::Tangent { multiplicity: 2 },
                    ..
                }
            ))
            .count(),
        2
    );
    let short = cylinder_cylinder(
        a,
        b,
        Options {
            max_boxes: 1,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(short.coverage, Coverage::Incomplete);
    assert_eq!(short.unresolved[0].reason, UnresolvedReason::BudgetExceeded);
    for y in [2., 2_f64.next_up(), 2_f64.next_down()] {
        let other = FiniteCylinder {
            origin: [0., y, 0.],
            ..b
        };
        let report = cylinder_cylinder(a, other, Options::default()).unwrap();
        check(a, other, &report);
        if y == 2. {
            assert!(matches!(
                report.components.as_slice(),
                [C::Point {
                    contact: Contact::Tangent { multiplicity: 2 },
                    ..
                }]
            ));
        } else if y > 2. {
            assert!(matches!(report.components.as_slice(), [C::Empty]));
        } else {
            assert_eq!(report.components.len(), 4);
        }
    }
}
