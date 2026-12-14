use super::*;

fn quarter_circle() -> Curve {
    Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![1., 0.], vec![1., 1.], vec![0., 1.]],
        weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
        periodic: false,
    }
}

/// A rational cubic with interior knots of multiplicity one and two.
fn rational_cubic() -> Curve {
    Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 2., 2., 4., 4., 4., 4.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.5],
            vec![2., -1., 1.],
            vec![4., 0.5, 3.],
            vec![5., 3., 2.],
            vec![7., 1., -1.],
            vec![8., 0., 0.],
        ],
        weights: vec![1., 0.7, 2.5, 1.2, 0.4, 3., 1.],
        periodic: false,
    }
}

fn rational_surface() -> Surface {
    let control_points = (0..5)
        .map(|i| {
            (0..4)
                .map(|j| {
                    let (x, y) = (i as f64, j as f64);
                    vec![x, y, (0.7 * x).sin() * (0.9 * y + 0.3).cos() + 0.1 * x * y]
                })
                .collect()
        })
        .collect();
    let weights = (0..5)
        .map(|i| {
            (0..4)
                .map(|j| 1. + 0.3 * ((i * 3 + j * 5) % 4) as f64)
                .collect()
        })
        .collect();
    Surface {
        degree_u: 3,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 0., 1., 2., 2., 2., 2.],
        knots_v: vec![0., 0., 0., 1., 3., 3., 3.],
        control_points,
        weights,
        periodic_u: false,
        periodic_v: false,
    }
}

fn close(a: &[f64], b: &[f64], tolerance: f64) {
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(b) {
        assert!(
            (x - y).abs() <= tolerance * (1. + x.abs().max(y.abs())),
            "{a:?} vs {b:?}"
        );
    }
}

#[test]
fn low_orders_agree_with_curve_evaluation() {
    for curve in [quarter_circle(), rational_cubic()] {
        let [start, end] = curve.domain();
        for step in 0..=40 {
            let u = start + (end - start) * step as f64 / 40.;
            let evaluation = curve.evaluate(u).unwrap();
            let derivatives = curve.derivatives(u, 2).unwrap();
            close(&derivatives[0], &evaluation.point, 1e-13);
            // `evaluate` withholds derivatives it cannot define two-sided.
            if let Some(d1) = &evaluation.d1
                && evaluation.derivative_side == "two_sided"
            {
                close(&derivatives[1], d1, 1e-11);
            }
            if let Some(d2) = &evaluation.d2
                && evaluation.derivative_side == "two_sided"
            {
                close(&derivatives[2], d2, 1e-10);
            }
        }
    }
}

#[test]
fn curve_derivatives_reproduce_the_taylor_expansion() {
    // (parameter, step) pairs that stay inside one knot span.
    for (curve, samples) in [
        (quarter_circle(), vec![(0.3, 0.02), (0.6, -0.015)]),
        (
            rational_cubic(),
            vec![(0.4, 0.01), (1.5, -0.012), (3., 0.015)],
        ),
    ] {
        for (u, h) in samples {
            let derivatives = curve.derivatives(u, 12).unwrap();
            let mut series = vec![0.; derivatives[0].len()];
            let mut term = 1.;
            for (k, derivative) in derivatives.iter().enumerate() {
                if k > 0 {
                    term *= h / k as f64;
                }
                for (sum, value) in series.iter_mut().zip(derivative) {
                    *sum += term * value;
                }
            }
            close(&series, &curve.evaluate(u + h).unwrap().point, 1e-11);
        }
    }
}

#[test]
fn circle_derivatives_satisfy_the_differentiated_unit_norm() {
    let curve = quarter_circle();
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    for u in [0., 0.2, 0.5, 0.9, 1.] {
        let d = curve.derivatives(u, 4).unwrap();
        // Derivatives of |C|^2 = 1 of orders one to four all vanish.
        assert!((dot(&d[0], &d[0]) - 1.).abs() < 1e-14);
        assert!(dot(&d[0], &d[1]).abs() < 1e-13);
        assert!((dot(&d[1], &d[1]) + dot(&d[0], &d[2])).abs() < 1e-12);
        assert!((3. * dot(&d[1], &d[2]) + dot(&d[0], &d[3])).abs() < 1e-11);
        let fourth = 3. * dot(&d[2], &d[2]) + 4. * dot(&d[1], &d[3]) + dot(&d[0], &d[4]);
        assert!(fourth.abs() < 1e-10, "{fourth}");
    }
}

#[test]
fn polynomial_pieces_vanish_above_their_degree() {
    let mut curve = rational_cubic();
    curve.weights = vec![1.; 7];
    let d = curve.derivatives(0.5, 6).unwrap();
    assert!(d[3].iter().any(|v| v.abs() > 1e-3));
    for higher in &d[4..] {
        assert!(higher.iter().all(|v| *v == 0.), "{higher:?}");
    }
    // The third derivative is constant on a span of a cubic.
    close(&d[3], &curve.derivatives(0.9, 3).unwrap()[3], 1e-10);
}

#[test]
fn knots_and_domain_ends_take_the_documented_side() {
    let curve = rational_cubic();
    // Double knot at 2: C1 only, so the second derivative is one-sided.
    let at = curve.derivatives(2., 2).unwrap();
    let right = curve.derivatives(2. + 1e-9, 2).unwrap();
    let left = curve.derivatives(2. - 1e-9, 2).unwrap();
    close(&at[2], &right[2], 1e-6);
    assert!(
        at[2]
            .iter()
            .zip(&left[2])
            .any(|(a, b)| (a - b).abs() > 1e-2)
    );
    close(&at[1], &left[1], 1e-6);
    // The end of the domain belongs to the last span.
    let end = curve.derivatives(4., 3).unwrap();
    close(&end[0], &[8., 0., 0.], 1e-14);
    close(&end[3], &curve.derivatives(4. - 1e-9, 3).unwrap()[3], 1e-5);
}

#[test]
fn low_orders_agree_with_surface_evaluation() {
    let surface = rational_surface();
    for (u, v) in [(0.25, 0.5), (1.5, 2.), (0.9, 0.1), (1.99, 2.9)] {
        let evaluation = surface.evaluate(u, v).unwrap();
        let d = surface.derivatives(u, v, 2).unwrap();
        assert_eq!(d.iter().map(Vec::len).collect::<Vec<_>>(), [3, 2, 1]);
        close(&d[0][0], &evaluation.point, 1e-13);
        let (du, dv) = evaluation.first_derivatives().unwrap();
        close(&d[1][0], &du, 1e-11);
        close(&d[0][1], &dv, 1e-11);
        let (duu, duv, dvv) = evaluation.second_derivatives().unwrap();
        close(&d[2][0], &duu, 1e-10);
        close(&d[1][1], &duv, 1e-10);
        close(&d[0][2], &dvv, 1e-10);
    }
}

#[test]
fn surface_derivatives_reproduce_the_taylor_expansion() {
    let surface = rational_surface();
    for (u, v, hu, hv) in [(0.4, 0.5, 0.02, -0.015), (1.5, 2., -0.02, 0.025)] {
        let order = 12;
        let d = surface.derivatives(u, v, order).unwrap();
        let mut series = [0.; 3];
        let mut term_u = 1.;
        for (k, row) in d.iter().enumerate().take(order + 1) {
            if k > 0 {
                term_u *= hu / k as f64;
            }
            let mut term = term_u;
            for (l, cell) in row.iter().enumerate().take(order - k + 1) {
                if l > 0 {
                    term *= hv / l as f64;
                }
                for axis in 0..3 {
                    series[axis] += term * cell[axis];
                }
            }
        }
        let expected = surface.evaluate(u + hu, v + hv).unwrap().point;
        close(&series, &expected, 1e-10);
    }
}

#[test]
fn invalid_requests_are_refused() {
    let curve = quarter_circle();
    assert!(curve.derivatives(0.5, MAX_DERIVATIVE_ORDER + 1).is_err());
    assert!(curve.derivatives(1.5, 1).is_err());
    assert!(curve.derivatives(f64::NAN, 1).is_err());
    assert_eq!(curve.derivatives(0.5, 0).unwrap().len(), 1);
    let surface = rational_surface();
    assert!(surface.derivatives(0.5, 9., 1).is_err());
    assert!(
        surface
            .derivatives(0.5, 0.5, MAX_DERIVATIVE_ORDER + 1)
            .is_err()
    );
}

#[test]
fn knot_limits_use_the_requested_rational_piece_including_high_orders() {
    let curve = Curve {
        degree: 1,
        knots: vec![-2., -2., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![2., 0.], vec![2., 4.]],
        weights: vec![1., 2., 1.],
        periodic: false,
    };
    let left = curve.derivatives_sided(0., 16, Side::Left).unwrap();
    let right = curve.derivatives_sided(0., 16, Side::Right).unwrap();
    assert_eq!(left[0], right[0]);
    assert_eq!(right, curve.derivatives(0., 16).unwrap());
    assert_eq!(left[1], vec![0.5, 0.]);
    assert_eq!(right[1], vec![0., 2.]);
    // x = 2 + 2t/(4+t) on the left, y = 4t/(2-t) on the right.
    let mut fact = 1.;
    for k in 1..=16 {
        fact *= k as f64;
        assert_eq!(left[k], vec![-2. * fact / (-4f64).powi(k as i32), 0.]);
        assert_eq!(right[k], vec![0., 4. * fact / 2f64.powi(k as i32)]);
    }
    assert!(curve.derivatives_sided(-2., 1, Side::Left).is_err());
    assert!(curve.derivatives_sided(1., 1, Side::Right).is_err());
    assert!(curve.derivatives_sided(f64::NAN, 1, Side::Right).is_err());
    assert!(basis_derivatives(1, &curve.knots, usize::MAX, 0., 1).is_err());
    assert!(basis_derivatives(1, &[0., 0., 0., 1., 1.], 1, 0., 1).is_err());
}

#[test]
fn periodic_limits_cross_the_authored_seam_and_retain_distinct_second_derivatives() {
    let curve = Curve {
        degree: 2,
        knots: vec![-2., -1., 0., 1., 2., 3., 4., 5.],
        control_points: vec![
            vec![1., 0.],
            vec![0., 1.],
            vec![-1., 0.],
            vec![1., 0.],
            vec![0., 1.],
        ],
        weights: vec![1., 1.5, 0.8, 1., 1.5],
        periodic: true,
    };
    let left = curve.derivatives_sided(0., 3, Side::Left).unwrap();
    let right = curve.derivatives_sided(3., 3, Side::Right).unwrap();
    assert_eq!(left, curve.derivatives(3., 3).unwrap());
    assert_eq!(right, curve.derivatives(0., 3).unwrap());
    assert_eq!(&left[..2], &right[..2]);
    assert_ne!(left[2], right[2]);
}

fn crease() -> Surface {
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., -1., 0., 1., 1.],
        knots_v: vec![-1., -1., 0., 1., 1.],
        control_points: [-1., 0., 1.]
            .into_iter()
            .map(|x: f64| {
                [-1., 0., 1.]
                    .into_iter()
                    .map(|y: f64| vec![x, y, x.abs() + 2. * y.abs() + x * y])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    }
}

#[test]
fn four_quadrants_have_independent_chart_tangents_and_normals() {
    let surface = crease();
    let sampler = crate::surface::SurfaceRefSampler::new(&surface).unwrap();
    let sides = [(Side::Left, -1f64), (Side::Right, 1f64)];
    for (su, a) in sides {
        for (sv, b) in sides {
            let jet = surface.derivatives_sided(0., 0., 2, [su, sv]).unwrap();
            assert_eq!(jet[0][0], [0.; 3]);
            assert_eq!(jet[1][0], [1., 0., a]);
            assert_eq!(jet[0][1], [0., 1., 2. * b]);
            assert_eq!(jet[1][1], [0., 0., 1.]);
            let normal = sampler
                .unit_normal_sided(0., 0., [su, sv])
                .unwrap()
                .unwrap();
            for (actual, expected) in normal.into_iter().zip([-a, -2. * b, 1.]) {
                assert!((actual - expected / 6f64.sqrt()).abs() < 1e-14)
            }
        }
    }
    assert!(
        sampler
            .unit_normal_sided(0., 1., [Side::Left, Side::Right])
            .is_err()
    );
    let mut pole = surface.clone();
    pole.control_points[0].fill(vec![0., 0., 0.]);
    assert!(
        crate::surface::SurfaceRefSampler::new(&pole)
            .unwrap()
            .unit_normal_sided(-1., 0., [Side::Auto; 2])
            .unwrap()
            .is_none()
    );
}

#[test]
fn no_interpolated_parameter_needed_in_a_one_ulp_span() {
    let x = 1f64;
    let y = x.next_up();
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., x, y, 2., 2.],
        control_points: vec![vec![0., 0.], vec![1., 0.], vec![1., 1.], vec![2., 1.]],
        weights: vec![1.; 4],
        periodic: false,
    };
    let at = curve.derivatives_sided(y, 1, Side::Left).unwrap();
    assert_eq!(at[0], vec![1., 1.]);
    assert_eq!(at[1], vec![0., 1. / (y - x)]);
}
