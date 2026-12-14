use super::*;

#[test]
fn rational_boundary_uses_its_active_origin_without_cancellation() {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0.1, 0., 0.], vec![0.1, 1., 0.]],
            vec![vec![0., 0., 1.], vec![0., 1., 1.]],
        ],
        weights: vec![vec![1., 2.], vec![1., 2.]],
        periodic_u: false,
        periodic_v: false,
    };
    let before = surface.clone();
    let mut cached = SurfaceEvaluator::new(&surface).unwrap();
    let snapshot = SurfaceSampler::new(&surface).unwrap();
    let borrowed = SurfaceRefSampler::new(&surface).unwrap();
    for i in 0..=20 {
        let v = i as f64 / 20.;
        let expected_y = 2. * v / (1. + v);
        let direct = surface.evaluate(1., v).unwrap();
        let ref_eval = borrowed.evaluate(1., v).unwrap();
        let ref_pt = borrowed.point(1., v).unwrap();
        let snap_pt = snapshot.point(1., v).unwrap();
        for axis in 0..3 {
            assert_eq!(ref_eval.point[axis].to_bits(), direct.point[axis].to_bits());
            assert_eq!(ref_pt[axis].to_bits(), direct.point[axis].to_bits());
            assert_eq!(snap_pt[axis].to_bits(), direct.point[axis].to_bits());
        }
        for p in [
            direct,
            cached.evaluate(1., v).unwrap(),
            snapshot.evaluate(1., v).unwrap(),
            ref_eval,
        ] {
            assert_eq!(p.point[0], 0., "v={v}: {:?}", p.point);
            assert_eq!(p.point[2], 1.);
            assert!((p.point[1] - expected_y).abs() <= 4. * f64::EPSILON);
            assert!(p.du.unwrap()[0] < 0.);
            assert!(p.dv.unwrap()[1] > 0.);
        }
    }
    assert_eq!(surface, before);
}

#[test]
fn point_only_surface_path_is_bit_identical_to_full_evaluation() {
    let mut seed = 0x1234_5678_9abc_def0_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for (degree_u, degree_v) in [(1usize, 1usize), (2, 2), (3, 1)] {
        let nu = degree_u + 2;
        let nv = degree_v + 2;
        let mut knots_u = vec![0.; degree_u + 1];
        knots_u.push(0.4);
        knots_u.extend(std::iter::repeat_n(1., degree_u + 1));
        let mut knots_v = vec![0.; degree_v + 1];
        knots_v.push(0.4);
        knots_v.extend(std::iter::repeat_n(1., degree_v + 1));
        let control_points = (0..nu)
            .map(|_| {
                (0..nv)
                    .map(|_| (0..3).map(|_| next() * 4. - 2.).collect::<Vec<f64>>())
                    .collect()
            })
            .collect();
        let weights = (0..nu)
            .map(|_| (0..nv).map(|_| 0.5 + next() * 2.).collect::<Vec<f64>>())
            .collect();
        let surface = Surface {
            degree_u,
            degree_v,
            knots_u,
            knots_v,
            control_points,
            weights,
            periodic_u: false,
            periodic_v: false,
        };
        surface.validate().unwrap();
        let sampler = SurfaceRefSampler::new(&surface).unwrap();
        for _ in 0..100 {
            let u = next();
            let v = next();
            let direct = surface.evaluate(u, v).unwrap().point;
            let point = sampler.point(u, v).unwrap();
            assert_eq!(
                direct.map(f64::to_bits),
                point.map(f64::to_bits),
                "degrees=({degree_u},{degree_v}) u={u} v={v}"
            );
        }
    }
}

#[test]
fn first_derivative_surface_path_is_bit_identical_to_full_evaluation() {
    let mut seed = 0xbeef_1234_5678_9abc_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for (degree_u, degree_v) in [(1usize, 1usize), (2, 2), (3, 1)] {
        let nu = degree_u + 2;
        let nv = degree_v + 2;
        let mut knots_u = vec![0.; degree_u + 1];
        knots_u.push(0.4);
        knots_u.extend(std::iter::repeat_n(1., degree_u + 1));
        let mut knots_v = vec![0.; degree_v + 1];
        knots_v.push(0.4);
        knots_v.extend(std::iter::repeat_n(1., degree_v + 1));
        let control_points = (0..nu)
            .map(|_| {
                (0..nv)
                    .map(|_| (0..3).map(|_| next() * 4. - 2.).collect::<Vec<f64>>())
                    .collect()
            })
            .collect();
        let weights = (0..nu)
            .map(|_| (0..nv).map(|_| 0.5 + next() * 2.).collect::<Vec<f64>>())
            .collect();
        let surface = Surface {
            degree_u,
            degree_v,
            knots_u,
            knots_v,
            control_points,
            weights,
            periodic_u: false,
            periodic_v: false,
        };
        surface.validate().unwrap();
        let sampler = SurfaceRefSampler::new(&surface).unwrap();
        for _ in 0..100 {
            let u = next();
            let v = next();
            let direct = surface.evaluate(u, v).unwrap();
            let (point, du, dv) = sampler.evaluate_first(u, v).unwrap();
            assert_eq!(direct.point.map(f64::to_bits), point.map(f64::to_bits));
            assert_eq!(direct.du.unwrap().map(f64::to_bits), du.map(f64::to_bits));
            assert_eq!(direct.dv.unwrap().map(f64::to_bits), dv.map(f64::to_bits));
        }
    }
}

#[test]
fn cached_evaluator_matches_direct_evaluation_on_random_surfaces() {
    let mut seed = 0x0bad_c0de_f00d_1234_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for (degree_u, degree_v) in [(1usize, 1usize), (2, 3), (3, 2)] {
        let nu = degree_u + 3;
        let nv = degree_v + 3;
        let mut knots_u = vec![0.; degree_u + 1];
        knots_u.extend([0.35, 0.8]);
        knots_u.extend(std::iter::repeat_n(1., degree_u + 1));
        let mut knots_v = vec![0.; degree_v + 1];
        knots_v.extend([0.2, 0.55]);
        knots_v.extend(std::iter::repeat_n(1., degree_v + 1));
        let control_points: Vec<Vec<Vec<f64>>> = (0..nu)
            .map(|_| {
                (0..nv)
                    .map(|_| (0..3).map(|_| next() * 4. - 2.).collect())
                    .collect()
            })
            .collect();
        let weights = (0..nu)
            .map(|_| (0..nv).map(|_| 0.5 + next() * 2.).collect())
            .collect();
        let surface = Surface {
            degree_u,
            degree_v,
            knots_u,
            knots_v,
            control_points,
            weights,
            periodic_u: false,
            periodic_v: false,
        };
        surface.validate().unwrap();
        let mut evaluator = SurfaceEvaluator::new(&surface).unwrap();
        for step in 0..=24 {
            let frac = step as f64 / 24.;
            let u = frac * 0.91 + 0.02;
            let v = (1. - frac) * 0.87 + 0.04;
            let direct = surface.evaluate(u, v).unwrap();
            let cached = evaluator.evaluate(u, v).unwrap();
            let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.);
            for axis in 0..3 {
                assert!(close(direct.point[axis], cached.point[axis]));
            }
            for (a, b) in [
                (direct.du, cached.du),
                (direct.dv, cached.dv),
                (direct.duu, cached.duu),
                (direct.duv, cached.duv),
                (direct.dvv, cached.dvv),
            ] {
                if let (Some(a), Some(b)) = (a, b) {
                    for axis in 0..3 {
                        assert!(close(a[axis], b[axis]));
                    }
                }
            }
            assert_eq!(direct.derivative_status, cached.derivative_status);
            assert_eq!(
                (direct.derivative_side_u, direct.derivative_side_v),
                (cached.derivative_side_u, cached.derivative_side_v)
            );
            match (direct.curvatures(), cached.curvatures()) {
                (Some((gk, hk)), Some((gc, hc))) => {
                    assert!(close(gk, gc));
                    assert!(close(hk, hc));
                }
                (None, None) => {}
                other => panic!("curvature availability mismatch: {other:?}"),
            }
        }
    }
}

#[test]
fn cached_evaluator_rounding_bound_covers_the_point_coordinate() {
    // `Evaluation::rounding_bound` is public evidence for the point only. The
    // cached evaluator keeps compensated accumulation for the point and plain
    // sums for derivatives; this locks the documented point contract across
    // the validated, cached and jet paths.
    let mut seed = 0xfeed_face_cafe_beef_u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut knots_u = vec![0.; 4];
    knots_u.push(0.35);
    knots_u.extend([1.; 4]);
    let mut knots_v = vec![0.; 3];
    knots_v.push(0.6);
    knots_v.extend([1.; 3]);
    let control_points = (0..5)
        .map(|_| {
            (0..4)
                .map(|_| (0..3).map(|_| next() * 6. - 3.).collect::<Vec<f64>>())
                .collect()
        })
        .collect();
    let weights = (0..5)
        .map(|_| (0..4).map(|_| 0.4 + next() * 2.).collect::<Vec<f64>>())
        .collect();
    let surface = Surface {
        degree_u: 3,
        degree_v: 2,
        knots_u,
        knots_v,
        control_points,
        weights,
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    let mut evaluator = SurfaceEvaluator::new(&surface).unwrap();
    let sampler = SurfaceSampler::new(&surface).unwrap();
    let borrowed = SurfaceRefSampler::new(&surface).unwrap();
    for step in 0..=32 {
        let frac = step as f64 / 32.;
        let u = frac * 0.93 + 0.01;
        let v = (1. - frac) * 0.88 + 0.03;
        let cached = evaluator.evaluate(u, v).unwrap();
        let snapshot = sampler.evaluate(u, v).unwrap();
        let direct = borrowed.evaluate(u, v).unwrap();
        let bound = cached
            .rounding_bound
            .expect("cached evaluator exposes rounding evidence");
        assert!(
            bound.is_finite() && bound >= 0.,
            "u={u} v={v}: bound={bound}"
        );
        for axis in 0..3 {
            let target = direct.point[axis];
            assert!(
                (cached.point[axis] - target).abs() <= bound,
                "u={u} v={v} axis={axis}: cached {:?} exceeds bound {bound} for {target}",
                cached.point[axis]
            );
            assert!(
                (snapshot.point[axis] - target).abs() <= bound,
                "u={u} v={v} axis={axis}: sampler {:?} exceeds bound {bound} for {target}",
                snapshot.point[axis]
            );
        }
        let close = |a: f64, b: f64| (a - b).abs() <= 1e-12 * a.abs().max(b.abs()).max(1.);
        for (a, b) in [
            (cached.du, direct.du),
            (cached.dv, direct.dv),
            (cached.duu, direct.duu),
            (cached.duv, direct.duv),
            (cached.dvv, direct.dvv),
        ] {
            if let (Some(a), Some(b)) = (a, b) {
                for axis in 0..3 {
                    assert!(
                        close(a[axis], b[axis]),
                        "u={u} v={v} axis={axis}: {a:?} vs {b:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn point_and_first_paths_are_bit_identical_on_periodic_surfaces() {
    let periodic_u = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![1., 0., 0.], vec![1., 0., 1.]],
            vec![vec![0., 1., 0.], vec![0., 1., 1.]],
            vec![vec![1., 0., 0.], vec![1., 0., 1.]],
        ],
        weights: vec![vec![1., 1.]; 3],
        periodic_u: true,
        periodic_v: false,
    };
    let periodic_v = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![-1., 0., 1., 2., 3.],
        control_points: vec![
            vec![vec![1., 0., 0.], vec![0., 1., 0.], vec![1., 0., 0.]],
            vec![vec![1., 0., 1.], vec![0., 1., 1.], vec![1., 0., 1.]],
        ],
        weights: vec![vec![1.; 3]; 2],
        periodic_u: false,
        periodic_v: true,
    };
    for (surface, [u0, u1], [v0, v1]) in [
        (periodic_u, [0., 2.], [0., 1.]),
        (periodic_v, [0., 1.], [0., 2.]),
    ] {
        surface.validate().unwrap();
        let sampler = SurfaceRefSampler::new(&surface).unwrap();
        for i in 0..=32 {
            let u = u0 + (u1 - u0) * i as f64 / 32.;
            for j in 0..=8 {
                let v = v0 + (v1 - v0) * j as f64 / 8.;
                let direct = surface.evaluate(u, v).unwrap();
                let point = sampler.point(u, v).unwrap();
                assert_eq!(direct.point.map(f64::to_bits), point.map(f64::to_bits));
                // The periodic seam may publish no two-sided derivative; its
                // point clock must still agree bit-for-bit with the full path.
                if let (Some(du_ref), Some(dv_ref)) = (direct.du, direct.dv) {
                    let (first_point, du, dv) = sampler.evaluate_first(u, v).unwrap();
                    assert_eq!(
                        direct.point.map(f64::to_bits),
                        first_point.map(f64::to_bits)
                    );
                    assert_eq!(du_ref.map(f64::to_bits), du.map(f64::to_bits));
                    assert_eq!(dv_ref.map(f64::to_bits), dv.map(f64::to_bits));
                }
            }
        }
    }
}
