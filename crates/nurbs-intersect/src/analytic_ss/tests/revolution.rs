use super::*;
use AnalyticSsComponent as C;
const Z: [f64; 3] = [0., 0., 3.];
const O: [f64; 3] = [0.; 3];
fn ring(center: [f64; 3]) -> RingTorus {
    RingTorus {
        center,
        axis: Z,
        major: 3.,
        minor: 1.,
    }
}
fn cone() -> FiniteCone {
    FiniteCone {
        apex: O,
        axis: Z,
        radius: 4.,
        height: 4.,
    }
}
fn cylinder() -> FiniteCylinder {
    FiniteCylinder {
        origin: O,
        direction: [0., 0., -4.],
        radius: 3.,
        height: [-4., 4.],
    }
}
fn check(r: Report<C>, audit: impl Fn([f64; 3])) -> Report<C> {
    verify_complete_report(&r, false).unwrap();
    assert!(!r.components.is_empty() && !matches!(r.components[0], C::Empty));
    for part in &r.components {
        for i in 0..=48 {
            audit(
                part.evaluate_at(f64::from(i) / 48., f64::from((i * 13) % 49) / 48.)
                    .unwrap(),
            );
        }
    }
    r
}
fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 2e-10, "{a} != {b}");
}
fn torus(t: RingTorus, p: [f64; 3]) {
    let [x, y, z] = sub(p, t.center);
    close((x.hypot(y) - t.major).hypot(z), t.minor);
}
fn empty(r: Report<C>) {
    verify_complete_report(&r, false).unwrap();
    assert!(
        matches!(r.components.as_slice(), [C::Empty]),
        "{:?}",
        r.components
    );
}
#[test]
fn coaxial_tori_resolve_both_parallels_tangency_and_full_chart() {
    let a = ring(O);
    for (gap, n) in [(1., 2), (2_f64.next_down(), 2), (2., 1)] {
        let b = RingTorus {
            axis: [0., 0., -2.],
            ..ring([0., 0., gap])
        };
        let r = check(oriented_tori(a, b, Options::default()).unwrap(), |p| {
            torus(a, p);
            torus(b, p)
        });
        assert_eq!(r.components.len(), n);
        if n == 1 {
            assert!(matches!(
                r.components[0],
                C::TangentCircle {
                    radius: 3.,
                    multiplicity: 2,
                    ..
                }
            ));
        }
    }
    empty(oriented_tori(a, ring([0., 0., 2_f64.next_up()]), Options::default()).unwrap());
    let same = check(oriented_tori(a, a, Options::default()).unwrap(), |p| {
        torus(a, p)
    });
    assert!(matches!(
        same.components.as_slice(),
        [C::CoincidentTorus(_)]
    ));
}
#[test]
fn separated_tori_shared_tips_and_off_axis_quartics() {
    let a = ring(O);
    for offset in [[1., 0., 0.], [4., 2., 0.5], [8., 0., 0.], [2., 0., 2.]] {
        let b = ring(offset);
        let r = check(oriented_tori(a, b, Options::default()).unwrap(), |p| {
            torus(a, p);
            torus(b, p)
        });
        if offset[0] == 8. || offset[2] == 2. {
            assert_eq!(r.components.len(), if offset[0] == 8. { 1 } else { 2 });
            assert!(r.components.iter().all(|p| matches!(
                p,
                C::Point {
                    contact: Contact::Tangent { multiplicity: 2 },
                    ..
                }
            )));
        }
    }
    empty(oriented_tori(a, ring([8_f64.next_up(), 0., 0.]), Options::default()).unwrap());
}
#[test]
fn sphere_and_torus_include_the_double_meridian_and_inner_tips() {
    let a = ring(O);
    for (center, radius) in [
        (O, 2.),
        (O, 3.),
        ([1., 0., 0.], 1.),
        ([3., 0., 0.], 1.),
        ([1.5, 1., 0.5], 2.5),
    ] {
        let r = check(
            sphere_torus(center, radius, a, Options::default()).unwrap(),
            |p| {
                torus(a, p);
                close(norm(sub(p, center)), radius);
            },
        );
        if center[0] == 3. {
            assert!(matches!(
                r.components.as_slice(),
                [C::TangentCircle {
                    radius: 1.,
                    multiplicity: 2,
                    ..
                }]
            ));
        }
        if center == O && radius == 2. {
            assert!(matches!(
                r.components.as_slice(),
                [C::TangentCircle { radius: 2., .. }]
            ));
        }
    }
    empty(sphere_torus(O, 2_f64.next_down(), a, Options::default()).unwrap());
}
#[test]
fn sphere_cuts_a_cone_near_a_pole_and_on_the_rim() {
    for (center, radius) in [
        (O, 2.),
        ([0., 0., 2.], 2.),
        ([2., 1., 1.], 1.75),
        ([3., 0., 4.], 1.),
    ] {
        check(
            cone_sphere(cone(), center, radius, Options::default()).unwrap(),
            |p| {
                close(norm(sub(p, center)), radius);
                close(p[0].hypot(p[1]), p[2]);
                assert!((0. ..=4.).contains(&p[2]));
            },
        );
    }
    let a = FiniteCone {
        axis: [1., 2., 3.],
        ..cone()
    };
    check(
        cone_sphere(a, [0., 1., 1.], 2., Options::default()).unwrap(),
        |p| {
            let z = dot(normalize(a.axis).unwrap(), p);
            close(norm(sub(p, [0., 1., 1.])), 2.);
            close(norm(p), z * 2_f64.sqrt());
        },
    );
}
#[test]
fn clipped_cylinder_and_cone_profiles() {
    let a = ring(O);
    let y = cylinder();
    let r = check(cylinder_torus(y, a, Options::default()).unwrap(), |p| {
        torus(a, p);
        close(p[0].hypot(p[1]), 3.);
    });
    assert_eq!(r.components.len(), 2);
    let y = FiniteCylinder {
        origin: [1., 0., 0.],
        height: [-0.5, 0.25],
        ..y
    };
    check(cylinder_torus(y, a, Options::default()).unwrap(), |p| {
        torus(a, p);
        close((p[0] - 1.).hypot(p[1]), 3.);
        assert!((-0.25..=0.5).contains(&p[2]));
    });
    let t = ring([1., 0., 3.]);
    check(cone_torus(cone(), t, Options::default()).unwrap(), |p| {
        torus(t, p);
        close(p[0].hypot(p[1]), p[2]);
    });
    let y = FiniteCylinder {
        origin: [1., 0., 4.],
        height: [0., 2.],
        ..y
    };
    check(cone_cylinder(cone(), y, Options::default()).unwrap(), |p| {
        close((p[0] - 1.).hypot(p[1]), 3.);
        close(p[0].hypot(p[1]), p[2]);
        assert!((2. ..=4.).contains(&p[2]));
    });
}
#[test]
fn arbitrary_skew_tori_and_budget_exhaustion_never_return_false_exclusions() {
    let a = ring(O);
    let b = RingTorus {
        axis: [0., 1., 0.],
        ..a
    };
    assert_eq!(
        oriented_tori(a, b, Options::default()).unwrap().coverage,
        Coverage::Incomplete
    );
    let tight = Options {
        max_boxes: 1,
        ..Options::default()
    };
    let r = oriented_tori(a, ring([1., 1., 0.25]), tight).unwrap();
    assert_eq!(r.coverage, Coverage::Incomplete);
    assert!(r.components.is_empty() && !r.unresolved.is_empty());
    assert!(sphere_torus(O, 0., a, Options::default()).is_err());
}
