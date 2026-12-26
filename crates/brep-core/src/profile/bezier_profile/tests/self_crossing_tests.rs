use super::*;

/// Area under the even-odd rule, counted along many level lines.
fn even_odd_area(wire: &[Curve]) -> f64 {
    let outline: Vec<[f64; 2]> = wire
        .iter()
        .flat_map(|c| (0..400).map(|i| c.evaluate(i as f64 / 400.).unwrap().point))
        .map(|p| [p[0], p[1]])
        .collect();
    let (low, high) = outline
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
            (a.min(p[1]), b.max(p[1]))
        });
    let step = (high - low) / 4000.;
    let level = |i: usize| -> f64 {
        let y = low + (i as f64 + 0.5) * step;
        let mut hits: Vec<f64> = (0..outline.len())
            .filter_map(|i| {
                let (p, q) = (outline[i], outline[(i + 1) % outline.len()]);
                ((p[1] <= y) != (q[1] <= y))
                    .then(|| p[0] + (q[0] - p[0]) * (y - p[1]) / (q[1] - p[1]))
            })
            .collect();
        hits.sort_by(f64::total_cmp);
        hits.chunks(2).map(|h| h[1] - h[0]).sum()
    };
    (0..4000).map(|i| level(i) * step).sum()
}

#[test]
fn smooth_self_crossing_boundaries_keep_their_even_odd_area() {
    let mut seed = 7u64;
    let mut random = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (seed >> 40) as f64 / (1u64 << 24) as f64
    };
    for (degree, rational) in [(2, false), (2, true), (3, false), (3, true)] {
        let mut refusals = Vec::new();
        for _ in 0..12 {
            const N: usize = 8;
            let p: [[f64; 2]; N] =
                std::array::from_fn(|_| [random() * 40. - 20., random() * 40. - 20.]);
            let mix = |i: usize, t: f64| -> Vec<f64> {
                let (a, b) = (p[i % N], p[(i + 1) % N]);
                (0..2).map(|k| a[k] + (b[k] - a[k]) * t).collect()
            };
            let mid = |a: &[f64], b: &[f64]| -> Vec<f64> {
                a.iter().zip(b).map(|(a, b)| (a + b) / 2.).collect()
            };
            let mut wire: Vec<Curve> = (0..N)
                .map(|i| {
                    let mut weights = vec![1.; degree + 1];
                    if rational {
                        weights[1..degree].fill_with(|| 0.5 + random());
                    }
                    let (third, two) = (1. / 3., 2. / 3.);
                    let control_points = if degree == 2 {
                        vec![mix(i, 0.5), p[(i + 1) % N].to_vec(), mix(i + 1, 0.5)]
                    } else {
                        vec![
                            mid(&mix(i, two), &mix(i + 1, third)),
                            mix(i + 1, third),
                            mix(i + 1, two),
                            mid(&mix(i + 1, two), &mix(i + 2, third)),
                        ]
                    };
                    let mut knots = vec![0.; degree + 1];
                    knots.extend(vec![1.; degree + 1]);
                    Curve {
                        degree,
                        knots,
                        control_points,
                        weights,
                        periodic: false,
                    }
                })
                .collect();
            for i in 0..N {
                let end = wire[i].control_points[degree].clone();
                wire[(i + 1) % N].control_points[0] = end;
            }
            let result = match super::normalize(std::slice::from_ref(&wire), 1e-7) {
                Ok(result) => result,
                Err(error) => {
                    refusals.push(error);
                    continue;
                }
            };
            let area: f64 = result
                .iter()
                .map(|w| super::signed_area(w, 1e-7).unwrap())
                .sum();
            let expected = even_odd_area(&wire);
            assert!((area / expected - 1.).abs() < 3e-3, "{area} {expected}");
        }
        // Only a region that touches itself in a point may be refused.
        assert!(
            refusals.len() <= 2 && refusals.iter().all(|e| e.message.contains("intersection")),
            "degree {degree}, rational {rational}: {refusals:?}"
        );
    }
}
