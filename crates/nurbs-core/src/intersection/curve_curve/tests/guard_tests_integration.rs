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

    #[test]
    fn span_hull_ranges_contain_trimmed_span_hulls_for_random_curves() {
        // The untouched initial span-pair boxes use authored span controls
        // instead of a knot-insertion trim; that hull must contain the trimmed
        // curve's control hull, so Bernstein exclusion stays conservative.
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
                let open = curve.clone();
                for span in degree..n {
                    let (a, b) = (open.knots[span], open.knots[span + 1]);
                    if a >= b {
                        continue;
                    }
                    let Some(hull) = span_hull(&open, [a, b]) else {
                        panic!("span interval must match one original span");
                    };
                    let trimmed = open.trim(a, b).unwrap();
                    let exact = homogeneous4(&trimmed).unwrap();
                    let authored = hull_ranges(&hull);
                    let trimmed_ranges = hull_ranges(&exact);
                    for axis in 0..3 {
                        assert!(
                            authored[axis][0] <= trimmed_ranges[axis][0]
                                && trimmed_ranges[axis][1] <= authored[axis][1],
                            "degree={degree} n={n} span={span} axis={axis}: authored {:?} must contain trimmed {:?}",
                            authored[axis],
                            trimmed_ranges[axis]
                        );
                    }
                }
            }
        }
    }
