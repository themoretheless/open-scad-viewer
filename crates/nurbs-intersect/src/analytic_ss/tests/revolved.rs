use super::*;
use AnalyticSsComponent as C;
const Z: [f64; 3] = [0., 0., 1.];

fn audit(report: &Report<C>, check: impl Fn([f64; 3])) {
    verify_complete_report(report, false).unwrap();
    assert!(!report.components.is_empty());
    for c in &report.components {
        if matches!(c, C::Empty) {
            continue;
        }
        for k in 0..=64 {
            check(c.evaluate(f64::from(k) / 64.).unwrap());
        }
        assert!(c.evaluate(f64::NAN).is_err());
        assert!(c.evaluate(1.1).is_err());
    }
}

fn torus(normal: [f64; 3], offset: f64, r: f64) -> Report<C> {
    let p = Plane { normal, offset };
    let report = plane_torus(p, [0.; 3], [0., 0., -2.], 5., r, Options::default()).unwrap();
    audit(&report, |[x, y, z]| {
        let plane = dot(normal, [x, y, z]) - offset;
        let profile = (x.hypot(y) - 5.).hypot(z) - r;
        assert!(
            plane.abs() < 2e-11 && profile.abs() < 2e-11,
            "{x},{y},{z} residuals {plane} {profile}"
        );
    });
    report
}
#[test]
fn torus_parallel_meridian_cassini_and_ordinary_oblique_profiles() {
    for (n, b, r, arcs) in [
        (Z, 0.75, 1., 2),
        ([1., 0., 0.], 0., 1., 2),
        ([1., 0., 0.], 2., 1., 2),
        ([1., 0., 0.], 4.5, 1., 2),
        ([1., 0., 0.], 5., 1., 2),
        ([1., 0., 5.], 0., 2., 4),
        ([1., 0., 5.], 2., 2., 4),
        ([4., 3., 2.], -11., 3., 2),
    ] {
        let report = torus(n, b, r);
        assert_eq!(report.components.len(), arcs, "{report:?}");
    }
    for (n, b) in [(Z, 1.), ([0., 0., -2.], 2.)] {
        let r = torus(n, b, 1.);
        assert!(matches!(
            r.components.as_slice(),
            [C::TangentCircle {
                multiplicity: 2,
                ..
            }]
        ));
    }
}
#[test]
fn oblique_plane_support_and_villarceau_factorization_are_exact() {
    let n = [3., 0., 4.];
    let r = torus(n, 0., 3.);
    assert!(matches!(
        r.components.as_slice(),
        [
            C::Circle { radius: 5., .. },
            C::Circle { radius: 5., .. },
            C::Point {
                contact: Contact::Tangent { multiplicity: 2 },
                ..
            },
            C::Point {
                contact: Contact::Tangent { multiplicity: 2 },
                ..
            }
        ]
    ));
    for b in [-20., 20.] {
        let r = torus(n, b, 1.);
        assert!(matches!(
            r.components.as_slice(),
            [C::Point {
                contact: Contact::Tangent { multiplicity: 2 },
                ..
            }]
        ));
    }
    let r = torus(n, 20_f64.next_up(), 1.);
    assert!(matches!(r.components.as_slice(), [C::Empty]));
    let r = torus(n, 20_f64.next_down(), 1.);
    assert!(matches!(
        r.components.as_slice(),
        [C::TorusArc(_), C::TorusArc(_)]
    ));
    let r = torus(n, 10., 1.);
    assert!(matches!(
        r.components[0],
        C::Point {
            contact: Contact::Tangent { multiplicity: 2 },
            ..
        }
    ));
}
fn pair(d: f64, s: f64, height: [f64; 2]) -> Report<C> {
    let r = cylinder_sphere([0.; 3], Z, 2., height, [d, 0., 0.], s, Options::default()).unwrap();
    audit(&r, |[x, y, z]| {
        assert!((x.hypot(y) - 2.).abs() < 2e-12);
        assert!(((x - d).hypot(y).hypot(z) - s).abs() < 2e-12);
        assert!(z >= height[0] - 1e-12 && z <= height[1] + 1e-12);
    });
    r
}
#[test]
fn cylinder_sphere_axial_clip_and_offset_quartic_contacts() {
    let full = [-10., 10.];
    for d in [1., 3.] {
        assert!(matches!(
            pair(d, 1., full).components.as_slice(),
            [C::Point {
                contact: Contact::Tangent { multiplicity: 2 },
                ..
            }]
        ));
        assert!(matches!(
            pair(d, 1_f64.next_down(), full).components.as_slice(),
            [C::Empty]
        ));
        assert_eq!(pair(d, 1_f64.next_up(), full).components.len(), 2);
    }
    assert!(matches!(
        pair(1., 3., full).components.as_slice(),
        [
            C::Point {
                contact: Contact::Tangent { multiplicity: 2 },
                ..
            },
            C::AxialArc(_),
            C::AxialArc(_),
            C::AxialArc(_),
            C::AxialArc(_)
        ]
    ));
    assert_eq!(pair(1., 4., full).components.len(), 4);
    assert_eq!(pair(1., 4., [2., 3.]).components.len(), 2);
    assert!(matches!(
        pair(2., 1., [1., 4.]).components.as_slice(),
        [C::Point {
            contact: Contact::Boundary,
            ..
        }]
    ));
    assert_eq!(pair(0., 3., [-5., 0.]).components.len(), 1);
    assert!(matches!(
        pair(0., 3., [-1., 1.]).components.as_slice(),
        [C::Empty]
    ));
    assert!(matches!(
        pair(0., 2., full).components.as_slice(),
        [C::TangentCircle {
            multiplicity: 2,
            ..
        }]
    ));
    assert!(cylinder_sphere([0.; 3], Z, 1., [1., 0.], [0.; 3], 1., Options::default()).is_err());
}

#[test]
fn oblique_sections_clip_to_the_actual_caps_and_keep_the_apex() {
    for (cone, n, d, parts) in [
        (true, [1., 0., 1.], 0., 1),
        (true, [1., 0., 0.5], 0., 2),
        (true, [1., 0., 2.], 0., 1),
        (true, [1., 0., 2.], 2., 1),
        (true, [1., 0., 1.], 1., 2),
        (true, [2., 0., 1.], 1., 2),
        (true, [1., 0., 1.], 8., 1),
        (false, [1., 0., 2.], 4., 1),
        (false, [1., 0., 2.], 0., 2),
        (false, [1., 0., 2.], 9., 1),
        (false, [2., 0., 1.], 2., 1),
        (false, [3., 0., 1.], 2., 2),
    ] {
        let plane = Plane {
            normal: n,
            offset: d,
        };
        let report = if cone {
            plane_cone(plane, [0.; 3], Z, 4., 4., Options::default()).unwrap()
        } else {
            plane_cylinder(plane, [0.; 3], Z, 1., [0., 4.], Options::default()).unwrap()
        };
        assert_eq!(report.components.len(), parts, "{report:?}");
        audit(&report, |[x, y, z]| {
            assert!((-1e-12..=4. + 1e-12).contains(&z));
            assert!((x.hypot(y) - if cone { z } else { 1. }).abs() < 1e-12);
            assert!((dot(n, [x, y, z]) - d).abs() < 1e-12);
        });
        if cone && n == [1., 0., 1.] && d == 0. {
            assert!(matches!(
                report.components.as_slice(),
                [C::TangentLine {
                    multiplicity: 2,
                    ..
                }]
            ));
        }
        if !cone && n == [1., 0., 2.] && d == 4. {
            let C::Ellipse { major, minor, .. } = report.components[0] else {
                panic!("{report:?}")
            };
            assert!((norm(major) - 5_f64.sqrt() / 2.).abs() < 1e-14 && norm(minor) == 1.);
        }
    }
}
#[test]
fn a_cap_is_not_a_distance_band() {
    let f = |z| {
        plane_cone(
            Plane {
                normal: Z,
                offset: z,
            },
            [0.; 3],
            Z,
            2.,
            4.,
            Options::default(),
        )
        .unwrap()
    };
    assert!(matches!(f(-1e-15).components.as_slice(), [C::Empty]));
    assert!(matches!(f(1e-15).components.as_slice(),[C::Circle{radius,..}] if *radius>0.));
    assert!(matches!(
        f(4_f64.next_up()).components.as_slice(),
        [C::Empty]
    ));
    let c = |offset| {
        plane_cylinder(
            Plane { normal: Z, offset },
            [0., 0., 4.],
            Z,
            2.,
            [0., 4.],
            Options::default(),
        )
        .unwrap()
    };
    assert!(matches!(
        c(8_f64.next_up()).components.as_slice(),
        [C::Empty]
    ));
    assert!(matches!(
        c(4_f64.next_down()).components.as_slice(),
        [C::Empty]
    ));
}
