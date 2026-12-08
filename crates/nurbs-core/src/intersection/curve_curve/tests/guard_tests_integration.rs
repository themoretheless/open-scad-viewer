    use super::*;

    fn bezier(points: &[[f64; 3]]) -> Curve {
        let n = points.len();
        Curve {
            degree: n - 1,
            knots: [vec![0.; n], vec![1.; n]].concat(),
            control_points: points.iter().map(|p| p.to_vec()).collect(),
            weights: vec![1.; n],
            periodic: false,
        }
    }

    #[test]
    fn nan_control_point_is_rejected_at_the_boundary() {
        let a = bezier(&[[0., 0., 0.], [1., 1., 0.]]);
        let mut b = bezier(&[[0., 1., 0.], [1., 0., 0.]]);
        b.control_points[1][0] = f64::NAN;
        let err = intersect_curve_curve_report(&a, &b, None).err().expect("invalid intersection input must fail");
        assert_eq!(err.code, crate::INVALID_INPUT, "{err:?}");
    }

    #[test]
    fn crossing_pair_resolves_with_guards_active() {
        // The unified guards must not perturb the certified result.
        let a = bezier(&[[0., 0., 0.], [2., 2., 0.]]);
        let b = bezier(&[[0., 2., 0.], [2., 0., 0.]]);
        let r = intersect_curve_curve_report(&a, &b, None).unwrap();
        assert_eq!(r.report.components.len(), 1);
        assert!(r.report.unresolved.is_empty());
        let c = &r.report.components[0];
        assert!((c.first - 0.5).abs() < 1e-9 && (c.second - 0.5).abs() < 1e-9);
        assert!(c.point.iter().all(|v| v.is_finite()));
    }

    #[test]
    fn krawczyk_newton_guard_matches_iteration_cap() {
        // Guard sized exactly at the Newton cap: 12 ticks pass, the 13th fails.
        let mut guard = Budget::with_iterations(12).unwrap().guard("cc_krawczyk_newton");
        for _ in 0..12 {
            guard.tick().unwrap();
        }
        let err = guard.tick().unwrap_err();
        assert_eq!(err.code, crate::RESOURCE_LIMIT, "{err:?}");
        assert!(err.contains("cc_krawczyk_newton"));
    }

    fn hulls_of(points: &[[f64; 4]]) -> [[f64; 2]; 3] {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in points {
            for axis in 0..3 {
                let x = p[axis] / p[3];
                lo[axis] = lo[axis].min(x.next_down());
                hi[axis] = hi[axis].max(x.next_up());
            }
        }
        [[lo[0], hi[0]], [lo[1], hi[1]], [lo[2], hi[2]]]
    }

    #[test]
    fn subdivided_span_hull_encloses_span_halves() {
        // Regression for the unsound round-7 shortcut: authored B-spline
        // controls are not Bernstein coefficients of a non-clamped span, so
        // their de Casteljau halves do not enclose the span halves. The
        // trim-based span hull is a true Bernstein net and must enclose every
        // half after `split_homogeneous`.
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        for degree in 1..=4usize {
            for n in (degree + 1..=degree + 8).step_by(2) {
                let mut knots = vec![0.; degree + 1];
                knots.extend((1..(n - degree)).map(|i| i as f64 / (n - degree) as f64));
                knots.extend(std::iter::repeat_n(1., degree + 1));
                let control_points: Vec<Vec<f64>> = (0..n)
                    .map(|_| (0..3).map(|_| next() * 4. - 2.).collect())
                    .collect();
                let weights: Vec<f64> = (0..n).map(|_| 0.4 + next() * 2.).collect();
                let curve = Curve {
                    degree,
                    knots,
                    control_points,
                    weights,
                    periodic: false,
                };
                curve.validate().unwrap();
                for span in degree..n {
                    let (a, b) = (curve.knots[span], curve.knots[span + 1]);
                    if a >= b {
                        continue;
                    }
                    let net = span_hull(&curve, [a, b]).unwrap();
                    let (left, right) = crate::intersection::split_homogeneous(&net);
                    let left_hull = hulls_of(&left);
                    let right_hull = hulls_of(&right);
                    let mid = a + (b - a) * 0.5;
                    for ((lo, hi), hull) in [((a, mid), left_hull), ((mid, b), right_hull)] {
                        for k in 0..=8 {
                            let t = lo + (hi - lo) * k as f64 / 8.;
                            let point = curve.evaluate(t).unwrap().point;
                            for axis in 0..3 {
                                assert!(
                                    hull[axis][0] <= point[axis] + 1e-12
                                        && point[axis] - 1e-12 <= hull[axis][1],
                                    "degree={degree} n={n} span={span} t={t} axis={axis}: {} not in {:?}",
                                    point[axis],
                                    hull[axis]
                                );
                            }
                        }
                    }
                }
            }
        }
    }
