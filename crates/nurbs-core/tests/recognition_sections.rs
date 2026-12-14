//! Recognition of authored *patches*, including a collapsed generator end.
//! A fit from a few cross sections alone must never qualify the support.
use nurbs_core::{
    analysis::analytic_recognition::{
        AnalyticPrimitive as P, certify_primitive, recognize_analytic_surface,
    },
    primitives,
    surface::Surface,
};

fn quarter(a: f64, b: f64) -> Surface {
    let net = [[1., 0.], [1., 1.], [0., 1.]];
    Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![-2., -2., 6., 6.],
        control_points: net
            .into_iter()
            .map(|[x, y]| vec![vec![x * a, y * a, 0.], vec![x * b, y * b, 8.]])
            .collect(),
        weights: vec![
            vec![1.; 2],
            vec![std::f64::consts::FRAC_1_SQRT_2; 2],
            vec![1.; 2],
        ],
        periodic_u: false,
        periodic_v: false,
    }
}

fn swapped(original: &Surface) -> Surface {
    let mut s = original.clone();
    std::mem::swap(&mut s.degree_u, &mut s.degree_v);
    std::mem::swap(&mut s.knots_u, &mut s.knots_v);
    s.control_points = (0..original.control_points[0].len())
        .map(|j| {
            original
                .control_points
                .iter()
                .map(|row| row[j].clone())
                .collect()
        })
        .collect();
    s.weights = (0..original.weights[0].len())
        .map(|j| original.weights.iter().map(|row| row[j]).collect())
        .collect();
    s
}

#[test]
fn angular_patches_can_be_transposed_and_shifted() {
    for radius in [0.125, 4., 21.] {
        let mut s = quarter(radius, radius);
        for p in s.control_points.iter_mut().flatten() {
            let (x, y, z) = (p[0], p[1], p[2]);
            p[0] = 100_000. + x;
            p[1] = -60_000. + 0.8 * y - 0.6 * z;
            p[2] = 80_000. + 0.6 * y + 0.8 * z;
        }
        for f in [swapped(&s), s] {
            let fit = recognize_analytic_surface(&f, 1e-7).unwrap().unwrap();
            let P::Cylinder {
                axis, radius: r, ..
            } = fit.primitive
            else {
                panic!("{fit:?}")
            };
            assert!((r - radius).abs() < 1e-7);
            assert!(((-0.6 * axis[1] + 0.8 * axis[2]).abs() - 1.).abs() < 1e-7);
            assert!(fit.distance_upper <= 1e-7);
        }
    }
}

#[test]
fn either_generator_end_may_collapse_but_a_damaged_pole_is_not_admitted() {
    for (a, b) in [(5., 0.), (0., 5.)] {
        let pole = if a == 0. { 0 } else { 1 };
        let base = quarter(a, b);
        let expected = P::Cone {
            apex: [0., 0., 8. * pole as f64],
            axis: [0., 0., if a == 0. { 1. } else { -1. }],
            half_angle: 0.625_f64.atan(),
        };
        let full = primitives::cone_frustum([0.; 3], a, b, 8.).unwrap();
        for s in [base.clone(), swapped(&base), full] {
            assert!(certify_primitive(&s, &expected).unwrap().unwrap() <= 1e-7);
            let r = recognize_analytic_surface(&s, 1e-7).unwrap().unwrap();
            assert!(matches!(r.primitive, P::Cone { .. }));
            assert!(r.distance_upper <= 1e-7);
        }
        let mut damaged = base;
        damaged.control_points[1][pole][1] += 0.01;
        assert!(
            certify_primitive(&damaged, &expected)
                .unwrap()
                .is_none_or(|d| d > 1e-7)
        );
        assert!(
            recognize_analytic_surface(&damaged, 1e-7)
                .unwrap()
                .is_none()
        );
    }
}

#[test]
fn an_elliptic_cylinder_and_a_spoiled_torus_are_not_circular_carriers() {
    let e = primitives::elliptic_cylinder([0.; 3], 3., 3.02, 4.).unwrap();
    assert!(recognize_analytic_surface(&e, 1e-7).unwrap().is_none());
    let mut t = primitives::torus([2., 3., 4.], 6., 1., 1.).unwrap();
    let r = recognize_analytic_surface(&t, 1e-7).unwrap().unwrap();
    assert!(matches!(r.primitive, P::Torus { .. }));
    t.control_points[1][1][2] += 0.01;
    assert!(
        certify_primitive(&t, &r.primitive)
            .unwrap()
            .is_none_or(|d| d > 1e-7)
    );
    assert!(recognize_analytic_surface(&t, 1e-7).unwrap().is_none());
}

#[test]
fn coefficient_overflow_cannot_certify_far_geometry_as_a_zero_residual() {
    let s = quarter(1., 1.);
    let huge = P::Sphere {
        center: [f64::MAX; 3],
        radius: f64::MAX,
    };
    assert!(certify_primitive(&s, &huge).unwrap().is_none());
}
