use super::*;
use AnalyticSsComponent as C;
const Z: [f64; 3] = [0., 0., 1.];
fn cone(apex: [f64; 3], axis: [f64; 3], radius: f64, height: f64) -> FiniteCone {
    FiniteCone {
        apex,
        axis,
        radius,
        height,
    }
}
fn check(a: FiniteCone, b: FiniteCone) -> Report<C> {
    let r = cone_cone(a, b, Options::default()).unwrap();
    verify_complete_report(&r, false).unwrap();
    for part in &r.components {
        if matches!(part, C::Empty) {
            continue;
        }
        for k in 0..=80 {
            let t = f64::from(k) / 80.;
            let p = part.evaluate_at(t, 1. - t).unwrap();
            for c in [a, b] {
                let axis = normalize(c.axis).unwrap();
                let delta = sub(p, c.apex);
                let z = dot(axis, delta);
                let radial = norm(sub(delta, mul(axis, z)));
                assert!(
                    (radial - c.radius * z / c.height).abs() < 1e-9,
                    "{part:?} {c:?} {p:?}"
                );
                assert!(z >= -1e-10 && z <= c.height + 1e-10, "{part:?} {c:?} z={z}");
            }
        }
    }
    r
}
#[test]
fn shared_apex_yields_two_one_or_zero_generators_by_exact_angle() {
    let a = cone([0.; 3], Z, 2., 2.);
    for (r, count) in [
        (1_f64.next_down(), 0),
        (1., 1),
        (1_f64.next_up(), 2),
        (2., 2),
    ] {
        let b = cone([0.; 3], [4., 0., 0.], r, 1.);
        for (u, v) in [(a, b), (b, a)] {
            let result = check(u, v);
            match count {
                0 => assert!(matches!(
                    result.components.as_slice(),
                    [C::Point {
                        contact: Contact::Boundary,
                        ..
                    }]
                )),
                1 => assert!(matches!(
                    result.components.as_slice(),
                    [C::TangentLine {
                        multiplicity: 2,
                        ..
                    }]
                )),
                _ => assert!(matches!(
                    result.components.as_slice(),
                    [C::Line { .. }, C::Line { .. }]
                )),
            }
        }
    }
}
#[test]
fn shifted_parallel_and_opposite_cones_clip_the_common_height() {
    let a = cone([0.; 3], Z, 3., 3.);
    for (b, kind) in [
        (cone([0.; 3], Z, 2., 2.), "band"),
        (cone([0.; 3], Z, 1., 2.), "point"),
        (cone([1., 0., 1.], Z, 4., 4.), "double"),
        (cone([1., 0., 1.], [0., 0., -2.], 2., 2.), "double"),
        (cone([0., 0., 3.], [0., 0., -2.], 2., 2.), "circle"),
        (cone([1., 0., 0.], Z, 2., 2.), "arcs"),
        (cone([1., 0., 0.], Z, 1., 2.), "arcs"),
        (cone([1., 0., 3.], [0., 0., -2.], 2., 2.), "arcs"),
        (cone([2., 0., 0.], Z, 1., 1.), "point"),
        (cone([2.1, 0., 0.], Z, 1., 1.), "empty"),
    ] {
        for (u, v) in [(a, b), (b, a)] {
            let result = check(u, v);
            let actual = match result.components.as_slice() {
                [
                    C::TangentLine {
                        multiplicity: 2, ..
                    },
                ] => "double",
                [C::AxialArc(_), C::AxialArc(_)] => "arcs",
                [C::Circle { .. }] => "circle",
                [C::Point { .. }] => "point",
                [C::CoincidentBand { .. }] => "band",
                [C::Empty] => "empty",
                other => panic!("{other:?}"),
            };
            assert_eq!(actual, kind, "{u:?} {v:?} {result:?}");
        }
    }
}
