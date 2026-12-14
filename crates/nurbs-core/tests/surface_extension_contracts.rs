use nurbs_core::{
    curve::Curve,
    curve_extension::{Continuity, End},
    editing::surface_extension::extend_surface,
    surface::{self, Axis},
};
fn near(a: [f64; 3], b: [f64; 3]) {
    for (a, b) in a.into_iter().zip(b) {
        assert!((a - b).abs() < 2e-11, "{a} vs {b}");
    }
}
#[test]
fn plane_extensions_follow_the_analytic_parameterization_for_all_four_ends() {
    let s = nurbs_core::patches::plane([1., 2., 3.], [2., 0., 0.], [0., 3., 0.]).unwrap();
    for axis in [Axis::U, Axis::V] {
        for end in [End::Start, End::Stop] {
            let r = extend_surface(&s, axis, end, 0.5, Continuity::C2).unwrap();
            let t = &r.surface;
            let u = [t.knots_u[t.degree_u], t.knots_u[t.control_points.len()]];
            let v = [t.knots_v[t.degree_v], t.knots_v[t.control_points[0].len()]];
            for i in 0..=10 {
                for j in 0..=10 {
                    let x = u[0] + (u[1] - u[0]) * i as f64 / 10.;
                    let y = v[0] + (v[1] - v[0]) * j as f64 / 10.;
                    near(
                        t.evaluate(x, y).unwrap().point,
                        [1. + 2. * x, 2. + 3. * y, 3.],
                    );
                }
            }
            assert!(r.stable);
            assert_eq!(r.achieved_continuity, Continuity::C2);
        }
    }
}
#[test]
fn multispan_rational_extrusion_keeps_the_old_parameter_rectangle() {
    let c = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 0.4, 1., 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.],
            vec![2.5, -1., 0.],
            vec![3.7, 1.4, 0.],
            vec![5., 0.2, 0.],
        ],
        weights: vec![1., 0.8, 1.3, 1., 1.],
        periodic: false,
    };
    let s = surface::extrude(&c, [0., 0., 2.]).unwrap();
    for end in [End::Start, End::Stop] {
        let r = extend_surface(&s, Axis::U, end, 0.05, Continuity::G2).unwrap();
        for i in 0..=30 {
            for j in 0..=5 {
                let u = i as f64 / 30.;
                let v = j as f64 / 5.;
                near(
                    s.evaluate(u, v).unwrap().point,
                    r.surface.evaluate(u, v).unwrap().point,
                );
            }
        }
    }
}
#[test]
fn varying_speeds_share_one_domain_and_invalid_requests_are_refused() {
    let mut s = nurbs_core::patches::plane([0.; 3], [1., 0., 0.], [0., 1., 0.]).unwrap();
    s.control_points[1][1][0] = 2.;
    s.validate().unwrap();
    let report = extend_surface(&s, Axis::U, End::Stop, 0.5, Continuity::G1).unwrap();
    assert!(report.stable);
    let target = report.surface.knots_u[2];
    assert!((target - 4. / 3.).abs() < 1e-14);
    for v in [0., 0.5, 1.] {
        near(
            report.surface.evaluate(target, v).unwrap().point,
            [target * (1. + v), v, 0.],
        );
    }
    let s = nurbs_core::patches::plane([0.; 3], [1., 0., 0.], [0., 1., 0.]).unwrap();
    for length in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(extend_surface(&s, Axis::U, End::Stop, length, Continuity::G1).is_err());
    }
    let mut bad = s;
    bad.weights.clear();
    assert!(extend_surface(&bad, Axis::V, End::Start, 0.5, Continuity::G1).is_err());
}

#[test]
fn fixed_parameter_continuation_handles_stationary_rows_and_a_reversed_clock() {
    use nurbs_core::editing::surface_extension::extend_surface_to_parameter;
    let mut s = nurbs_core::patches::plane([0.; 3], [1., 0., 0.], [0., 1., 0.]).unwrap();
    s.knots_u = vec![3., 3., 8., 8.];
    s.control_points[1][0] = s.control_points[0][0].clone();
    for (end, goal) in [(End::Start, 1.5), (End::Stop, 9.75)] {
        let r = extend_surface_to_parameter(&s, Axis::U, end, goal, Continuity::G2).unwrap();
        assert!(r.stable);
        let [a, b] = [r.surface.knots_u[1], r.surface.knots_u[2]];
        assert_eq!(if end == End::Start { a } else { b }, goal);
        for u in [a, 3., 6., 8., b] {
            for v in [0., 0.25, 0.75, 1.] {
                near(
                    r.surface.evaluate(u, v).unwrap().point,
                    [(u - 3.) / 5. * v, v, 0.],
                );
            }
        }
    }
    for bad in [f64::INFINITY, f64::NAN, 8., 7.] {
        assert!(extend_surface_to_parameter(&s, Axis::U, End::Stop, bad, Continuity::G2).is_err());
    }
}

#[test]
fn short_extensions_do_not_report_the_width_of_the_original_span_as_growth() {
    use nurbs_core::curve_extension::extend_curve_to_parameter;
    let c = Curve {
        degree: 2,
        knots: vec![-2., -2., -2., 0.125, 0.75, 3., 3., 3.],
        control_points: vec![
            vec![0., 0.],
            vec![1., 1.],
            vec![2., 1.],
            vec![3., 0.],
            vec![5., 1.],
        ],
        weights: vec![1., 0.75, 1.25, 2., 1.],
        periodic: false,
    };
    for (end, target) in [(End::Start, -2. - 1e-8), (End::Stop, 3. + 1e-8)] {
        let r = extend_curve_to_parameter(&c, end, target, Continuity::C2).unwrap();
        assert!(r.stable, "{}", r.extrapolation_growth);
        for k in [0.125, 0.75] {
            assert!(r.curve.knots.contains(&k));
        }
        assert_eq!(r.curve.domain()[usize::from(end == End::Stop)], target);
        for k in 0..=100 {
            let t = -2. + 5. * f64::from(k) / 100.;
            let a = c.evaluate(t).unwrap();
            let b = r.curve.evaluate(t).unwrap();
            for (x, y) in a.point.iter().zip(b.point) {
                assert!((x - y).abs() < 2e-12);
            }
        }
    }
}
