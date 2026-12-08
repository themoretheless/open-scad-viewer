use super::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }
    fn f64(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f64()
    }
}

/// Random clamped curve on [0, 1] with well-separated interior knots.
fn random_curve(rng: &mut Rng) -> Curve {
    let p = 1 + (rng.next() % 4) as usize;
    let interior = (rng.next() % 6) as usize;
    let mut knots = vec![0.; p + 1];
    for i in 0..interior {
        knots.push((i + 1) as f64 / (interior + 1) as f64);
    }
    knots.extend(vec![1.; p + 1]);
    let n = knots.len() - p - 1;
    let control_points = (0..n)
        .map(|_| (0..3).map(|_| rng.range(-5., 5.)).collect::<Vec<f64>>())
        .collect();
    let weights = (0..n).map(|_| rng.range(0.5, 2.)).collect();
    let curve = Curve {
        degree: p,
        knots,
        control_points,
        weights,
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn close(a: &[f64], b: &[f64], tol: f64) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| (x - y).abs() <= tol * (1. + x.abs().max(y.abs())))
}

#[test]
fn find_span_matches_linear_scan() {
    let mut rng = Rng(42);
    for _ in 0..30 {
        let c = random_curve(&mut rng);
        let (p, n) = (c.degree, c.control_points.len());
        for _ in 0..20 {
            let u = rng.range(0., 1.);
            let span = find_span(p, &c.knots, n, u).unwrap();
            let mut reference = p;
            while reference + 1 <= n - 1 && c.knots[reference + 1] <= u {
                reference += 1;
            }
            assert_eq!(span, reference);
            assert!(c.knots[span] <= u && u < c.knots[span + 1]);
        }
        assert_eq!(find_span(p, &c.knots, n, 1.).unwrap(), n - 1);
        assert_eq!(find_span(p, &c.knots, n, 0.).unwrap(), p);
        assert!(find_span(p, &c.knots, n, 1.5).is_err());
        assert!(find_span(p, &c.knots, n, -0.5).is_err());
    }
}

#[test]
fn basis_funs_ders_matches_full_basis() {
    let mut rng = Rng(7);
    for _ in 0..30 {
        let c = random_curve(&mut rng);
        let (p, n) = (c.degree, c.control_points.len());
        for _ in 0..25 {
            let u = rng.range(0., 1.);
            let span = find_span(p, &c.knots, n, u).unwrap();
            let local = basis_funs_ders(p, &c.knots, span, u, 2).unwrap();
            let scattered = local.scatter(p, &c.knots, n, u, false).unwrap();
            let full = basis(p, &c.knots, n, u, false).unwrap();
            assert!(
                close(&scattered.basis, &full.basis, 1e-9),
                "basis mismatch at {u}"
            );
            assert!(close(&scattered.d1, &full.d1, 1e-7), "d1 mismatch at {u}");
            assert!(close(&scattered.d2, &full.d2, 1e-5), "d2 mismatch at {u}");
            assert_eq!(scattered.continuity, full.continuity);
            assert_eq!(scattered.derivative_status, full.derivative_status);
            assert_eq!(scattered.derivative_side, full.derivative_side);
            assert!(local.values.iter().all(|v| *v >= 0.));
            assert!((local.values.iter().sum::<f64>() - 1.).abs() < 1e-12);
        }
    }
}

#[test]
fn evaluator_matches_evaluate() {
    let mut rng = Rng(11);
    for _ in 0..25 {
        let c = random_curve(&mut rng);
        let mut evaluator = CurveEvaluator::new(&c).unwrap();
        // Monotone sweep exercises the cached-span fast path.
        let samples: Vec<f64> = (0..=50).map(|i| i as f64 / 50.).collect();
        // Reverse sweep defeats the hint and exercises the fallback.
        let all: Vec<f64> = samples
            .iter()
            .chain(samples.iter().rev())
            .copied()
            .collect();
        for u in all {
            let fast = evaluator.evaluate(u).unwrap();
            let reference = c.evaluate(u).unwrap();
            assert!(
                close(&fast.point, &reference.point, 1e-9),
                "point mismatch at {u}"
            );
            match (&fast.d1, &reference.d1) {
                (Some(a), Some(b)) => assert!(close(a, b, 1e-6), "d1 mismatch at {u}"),
                (None, None) => {}
                _ => panic!("d1 availability mismatch at {u}"),
            }
            match (&fast.d2, &reference.d2) {
                (Some(a), Some(b)) => assert!(close(a, b, 1e-4), "d2 mismatch at {u}"),
                (None, None) => {}
                _ => panic!("d2 availability mismatch at {u}"),
            }
            assert_eq!(fast.continuity, reference.continuity);
            assert_eq!(fast.derivative_status, reference.derivative_status);
            assert_eq!(fast.derivative_side, reference.derivative_side);
            assert_eq!(fast.domain, reference.domain);
        }
    }
}

#[test]
fn de_boor_matches_evaluate() {
    let mut rng = Rng(23);
    for _ in 0..25 {
        let c = random_curve(&mut rng);
        for i in 0..=40 {
            let u = i as f64 / 40.;
            let a = c.evaluate_de_boor(u).unwrap();
            let b = c.evaluate(u).unwrap().point;
            assert!(close(&a, &b, 1e-9), "de Boor mismatch at {u}");
        }
    }
}

#[test]
fn refine_matches_repeated_insert() {
    let mut rng = Rng(31);
    for _ in 0..20 {
        let c = random_curve(&mut rng);
        if c.degree < 2 {
            continue;
        }
        let xs: Vec<f64> = (0..3)
            .map(|_| {
                loop {
                    let x = rng.range(0.05, 0.95);
                    if c.knots.iter().all(|k| *k != x) {
                        break x;
                    }
                }
            })
            .collect();
        let mut xs = xs;
        xs.sort_by(f64::total_cmp);
        let refined = c.refine(&xs).unwrap();
        let mut inserted = c.clone();
        for &x in &xs {
            inserted = inserted.insert(x, 1).unwrap();
        }
        assert_eq!(refined.knots, inserted.knots);
        assert_eq!(refined.degree, c.degree);
        assert_eq!(
            refined.control_points.len(),
            c.control_points.len() + xs.len()
        );
        for i in 0..=20 {
            let u = i as f64 / 20.;
            assert!(close(
                &refined.evaluate(u).unwrap().point,
                &c.evaluate(u).unwrap().point,
                1e-8,
            ));
        }
    }
}

#[test]
fn refine_validates_inputs() {
    let c = Curve::from_polyline(vec![vec![0., 0.], vec![1., 0.], vec![1., 1.]]).unwrap();
    assert!(c.refine(&[0.25, 0.75]).is_ok());
    assert!(c.refine(&[]).unwrap() == c);
    assert!(c.refine(&[0.75, 0.25]).is_err());
    assert!(c.refine(&[-0.1]).is_err());
    assert!(c.refine(&[2.1]).is_err());
    assert!(c.refine(&[0.5, 0.5, 0.5]).is_err());
}

#[test]
fn merge_near_knots_collapses_noise() {
    let c = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 0.5, 0.5 + 1e-12, 1., 1., 1., 1.],
        control_points: (0..6).map(|i| vec![i as f64, (i % 3) as f64, 0.]).collect(),
        weights: vec![1.; 6],
        periodic: false,
    };
    c.validate().unwrap();
    let merged = merge_near_knots(&c, 1e-9).unwrap();
    assert_eq!(merged.knots.len(), c.knots.len());
    assert_eq!(merged.knots[4], merged.knots[5]);
    assert_eq!(multiplicity_eps(&merged.knots, merged.knots[4], 0.), 2);
    for i in 0..=20 {
        let u = i as f64 / 20.;
        assert!(close(
            &merged.evaluate(u).unwrap().point,
            &c.evaluate(u).unwrap().point,
            1e-6,
        ));
    }
    assert!(merge_near_knots(&c, 0.).is_err());
}

#[test]
fn multiplicity_eps_counts_with_tolerance() {
    let knots = [0., 0., 0.25, 0.25 + 1e-13, 0.5, 1.];
    assert_eq!(multiplicity_eps(&knots, 0.25, 0.), 1);
    assert_eq!(multiplicity_eps(&knots, 0.25, 1e-12), 2);
    assert_eq!(multiplicity_eps(&knots, 0., 1e-12), 2);
}

#[test]
fn clamped_and_normalize_preserve_geometry() {
    let mut rng = Rng(37);
    for _ in 0..15 {
        let c = random_curve(&mut rng);
        let clamped = clamped(&c).unwrap();
        assert!(!clamped.periodic);
        assert_eq!(clamped.domain(), c.domain());
        assert_eq!(multiplicity(&clamped.knots, 0.), c.degree + 1);
        assert_eq!(multiplicity(&clamped.knots, 1.), c.degree + 1);
        let scaled = Curve {
            knots: c.knots.iter().map(|k| 2. + 3. * k).collect(),
            ..c.clone()
        };
        scaled.validate().unwrap();
        let normalized = normalize_knots(&scaled).unwrap();
        assert_eq!(normalized.domain(), [0., 1.]);
        for i in 0..=10 {
            let u = i as f64 / 10.;
            assert!(close(
                &clamped.evaluate(u).unwrap().point,
                &c.evaluate(u).unwrap().point,
                1e-9,
            ));
            assert!(close(
                &normalized.evaluate(u).unwrap().point,
                &scaled.evaluate(2. + 3. * u).unwrap().point,
                1e-9,
            ));
        }
    }
}

#[test]
fn evaluate_validated_skips_revalidation() {
    let c = Curve::from_polyline(vec![vec![0., 0.], vec![1., 1.], vec![2., 0.]]).unwrap();
    let a = c.evaluate(0.4).unwrap();
    let b = c.evaluate_validated(0.4).unwrap();
    assert!(close(&a.point, &b.point, 0.));
}

#[test]
fn repeated_evaluation_is_stable_and_finite() {
    let mut rng = Rng(101);
    let c = random_curve(&mut rng);
    let mut evaluator = CurveEvaluator::new(&c).unwrap();
    let mut checksum = 0.;
    for i in 0..100_000 {
        let u = (i % 1001) as f64 / 1000.;
        let e = evaluator.evaluate(u).unwrap();
        assert!(e.point.iter().all(|v| v.is_finite()));
        assert!(e.rounding_bound.is_finite() && e.rounding_bound >= 0.);
        checksum += e.point[0];
    }
    assert!(checksum.is_finite());
    // Cross-check a sample against the independent de Boor path.
    for i in 0..=20 {
        let u = i as f64 / 20.;
        assert!(close(
            &c.evaluate(u).unwrap().point,
            &c.evaluate_de_boor(u).unwrap(),
            1e-9,
        ));
    }
}

#[test]
fn curve_sampler_is_bit_exact_with_curve_evaluate_and_full_width_cox_de_boor() {
    fn reference_full_basis(
        p: usize,
        k: &[f64],
        n: usize,
        u: f64,
    ) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        let domain = [k[p], k[n]];
        let mut span = p;
        if u == domain[1] {
            span = n - 1;
            while span > 0 && k[span] == u {
                span -= 1;
            }
        } else {
            while span + 1 < k.len() && k[span + 1] <= u {
                span += 1;
            }
        }
        let mut b = vec![0.; k.len() - 1];
        b[span] = 1.;
        let mut d1 = vec![0.; b.len()];
        let mut d2 = d1.clone();
        for order in 1..=p {
            let mut next = vec![0.; k.len() - order - 1];
            let mut first = next.clone();
            let mut second = next.clone();
            for i in 0..next.len() {
                let left = k[i + order] - k[i];
                let right = k[i + order + 1] - k[i + 1];
                if left != 0. {
                    next[i] += (u - k[i]) / left * b[i];
                    first[i] += order as f64 / left * b[i];
                    second[i] += order as f64 / left * d1[i];
                }
                if right != 0. {
                    next[i] += (k[i + order + 1] - u) / right * b[i + 1];
                    first[i] -= order as f64 / right * b[i + 1];
                    second[i] -= order as f64 / right * d1[i + 1];
                }
            }
            b = next;
            d1 = first;
            d2 = second;
        }
        (b, d1, d2)
    }

    let mut rng = Rng(2026);
    let mut curves: Vec<Curve> = (0..20).map(|_| random_curve(&mut rng)).collect();
    // Repeated interior knot + rational weights + periodic curve + 2D pcurve.
    curves.push(Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 0.25, 0.5, 0.5, 0.75, 1., 1., 1., 1.],
        control_points: (0..8)
            .map(|i| vec![i as f64 * 0.7 - 1.2, (i * i) as f64 * 0.3, -2. + i as f64])
            .collect(),
        weights: vec![1., 0.7, 1.8, 0.5, 2.3, 0.9, 1.4, 1.],
        periodic: false,
    });
    curves.push(Curve {
        degree: 2,
        knots: vec![-2., -1., 0., 1., 2., 3., 4., 5.],
        control_points: vec![
            vec![1., 0., 0.5],
            vec![0., 1.2, -0.3],
            vec![-1., -0.4, 0.8],
            vec![1., 0., 0.5],
            vec![0., 1.2, -0.3],
        ],
        weights: vec![1., 1.5, 0.8, 1., 1.5],
        periodic: true,
    });
    let curve2d = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 0.4, 1., 1., 1.],
        control_points: vec![
            vec![0.1, 0.2],
            vec![0.5, 0.9],
            vec![0.8, -0.3],
            vec![1.2, 0.4],
        ],
        weights: vec![1., 1.7, 0.6, 1.1],
        periodic: false,
    };

    for c in &curves {
        let sampler = CurveSampler::new(c).unwrap();
        let [a, b] = c.domain();
        let (p, n) = (c.degree, c.control_points.len());
        for step in 0..=32 {
            let frac = step as f64 / 32.;
            let u = if step == 0 {
                a
            } else if step == 32 {
                b
            } else {
                a + frac * (b - a)
            };
            let (ref_b, ref_d1, ref_d2) = reference_full_basis(p, &c.knots, n, u);
            let got_b = basis(p, &c.knots, n, u, c.periodic).unwrap();
            for i in 0..n {
                assert_eq!(got_b.basis[i].to_bits(), ref_b[i].to_bits());
                assert_eq!(got_b.d1[i].to_bits(), ref_d1[i].to_bits());
                assert_eq!(got_b.d2[i].to_bits(), ref_d2[i].to_bits());
            }
            let ev = c.evaluate(u).unwrap();
            let sv = sampler.evaluate(u).unwrap();
            let p3 = sampler.point3(u).unwrap();
            let pf3 = sampler.point_at_fraction3(frac).unwrap();
            for axis in 0..3 {
                assert_eq!(sv.point[axis].to_bits(), ev.point[axis].to_bits());
                assert_eq!(p3[axis].to_bits(), ev.point[axis].to_bits());
                assert_eq!(pf3[axis].to_bits(), ev.point[axis].to_bits());
            }
            assert_eq!(sv.rounding_bound.to_bits(), ev.rounding_bound.to_bits());
        }
    }

    let sampler2d = CurveSampler::new(&curve2d).unwrap();
    for step in 0..=16 {
        let frac = step as f64 / 16.;
        let [a, b] = curve2d.domain();
        let u = if step == 0 {
            a
        } else if step == 16 {
            b
        } else {
            a + frac * (b - a)
        };
        let ev = curve2d.evaluate(u).unwrap();
        let p2 = sampler2d.point2(u).unwrap();
        let pf2 = sampler2d.point_at_fraction2(frac).unwrap();
        assert_eq!(p2[0].to_bits(), ev.point[0].to_bits());
        assert_eq!(p2[1].to_bits(), ev.point[1].to_bits());
        assert_eq!(pf2[0].to_bits(), ev.point[0].to_bits());
        assert_eq!(pf2[1].to_bits(), ev.point[1].to_bits());
    }
}

#[test]
fn validate_once_point_sampling_is_bit_identical_to_full_curve_evaluation() {
    let mut rng = Rng(0x5eed);
    for _ in 0..20 {
        for dim in [2usize, 3] {
            let mut curve = random_curve(&mut rng);
            curve.control_points = curve
                .control_points
                .into_iter()
                .map(|point| point.into_iter().take(dim).collect())
                .collect();
            curve.validate().unwrap();
            let sampler = CurveSampler::new(&curve).unwrap();
            for _ in 0..30 {
                let u = rng.range(0., 1.);
                let direct = curve.evaluate(u).unwrap().point;
                let sampled = match dim {
                    2 => sampler.point2(u).unwrap().to_vec(),
                    _ => sampler.point3(u).unwrap().to_vec(),
                };
                assert_eq!(direct, sampled, "dim={dim} u={u}");
            }
        }
    }
}

#[test]
fn first_derivative_sampling_is_bit_identical_to_full_curve_evaluation() {
    let mut rng = Rng(0xf157);
    for _ in 0..20 {
        let mut curve = random_curve(&mut rng);
        for point in &mut curve.control_points {
            point.truncate(2);
        }
        curve.validate().unwrap();
        let sampler = CurveSampler::new(&curve).unwrap();
        for _ in 0..30 {
            let u = rng.range(0., 1.);
            let direct = curve.evaluate(u).unwrap();
            let (point, first) = sampler.evaluate_first2(u).unwrap();
            assert_eq!(direct.point[..2], point);
            assert_eq!(direct.d1.unwrap()[..2], first);
        }
    }
}
