use super::*;
use AnalyticSsComponent as C;

fn plane(normal: [f64; 3], offset: f64) -> Plane {
    Plane { normal, offset }
}

#[test]
fn nearly_parallel_planes_have_an_unbounded_line_with_a_finite_anchor() {
    let tiny = 2_f64.powi(-500);
    let a = plane([1., 0., 0.], 0.);
    let b = plane([1., tiny, 0.], tiny);
    let r = plane_plane(a, b, Options::default()).unwrap();
    verify_complete_report(&r, false).unwrap();
    assert!(matches!(
        r.components.as_slice(),
        [C::InfiniteLine {
            origin: [0., 1., 0.],
            ..
        }]
    ));
    for t in [-1e8, 0., 5.] {
        assert_eq!(r.components[0].evaluate(t).unwrap(), [0., 1., t]);
    }
    assert!(r.components[0].evaluate(f64::INFINITY).is_err());
}

#[test]
fn common_plane_samples_cover_both_unbounded_coordinates() {
    let a = plane([1., 2., -2.], 3.);
    let b = plane([-2., -4., 4.], -6.);
    let r = plane_plane(a, b, Options::default()).unwrap();
    assert!(matches!(
        r.components.as_slice(),
        [C::CoincidentPlane { .. }]
    ));
    let p = r.components[0].evaluate_at(-2., 4.).unwrap();
    assert!((dot(a.normal, p) - 3.).abs() < 1e-14);
    assert!((norm(p) - 21_f64.sqrt()).abs() < 1e-14);
    let apart = plane_plane(a, plane(b.normal, b.offset.next_up()), Options::default()).unwrap();
    assert!(matches!(apart.components.as_slice(), [C::Empty]));
    assert!(plane_plane(a, plane([0.; 3], 0.), Options::default()).is_err());
}

#[test]
fn chords_survive_squaring_beyond_the_exponent_range() {
    for r in [2_f64.powi(-750), 2_f64.powi(750)] {
        let s = plane_sphere(plane([0., 0., r], 0.), [0.; 3], r, Options::default()).unwrap();
        assert!(matches!(s.components.as_slice(),[C::Circle{radius,..}] if *radius==r));
        let s = sphere_sphere([0.; 3], r, [r, 0., 0.], r, Options::default()).unwrap();
        let C::Circle { center, radius, .. } = s.components[0] else {
            panic!()
        };
        assert_eq!(center, [0.5 * r, 0., 0.]);
        assert!((radius / r - 0.75_f64.sqrt()).abs() < 1e-15);
        let gap = (2. * r).next_down();
        let near = sphere_sphere([0.; 3], r, [gap, 0., 0.], r, Options::default()).unwrap();
        assert!(matches!(near.components.as_slice(),[C::Circle{radius,..}] if *radius>0.));
    }
}
