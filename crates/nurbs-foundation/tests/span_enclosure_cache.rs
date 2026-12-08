//! Soundness and reuse contracts for the per-span homogeneous Bernstein cache.
use nurbs_foundation::distance::surface_distance::{SpanEnclosureCache, enclosure};
use nurbs_foundation::surface::Surface;

fn surface(degree: usize, clamped: bool) -> Surface {
    let mut knots = vec![0.; degree + 1];
    if !clamped {
        knots.extend([0.3, 0.7]);
    }
    knots.extend(std::iter::repeat_n(1., degree + 1));
    let n = knots.len() - degree - 1;
    let controls: Vec<Vec<Vec<f64>>> = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| {
                    let (x, y) = (i as f64 / (n - 1) as f64, j as f64 / (n - 1) as f64);
                    vec![x, y, 0.35 * (3. * x).sin() * (2. * y).cos()]
                })
                .collect()
        })
        .collect();
    let weights: Vec<Vec<f64>> = (0..n)
        .map(|i| {
            (0..n)
                .map(|j| 0.6 + ((i * 5 + j * 3) % 7) as f64 * 0.2)
                .collect()
        })
        .collect();
    Surface {
        degree_u: degree,
        degree_v: degree,
        knots_u: knots.clone(),
        knots_v: knots,
        control_points: controls,
        weights,
        periodic_u: false,
        periodic_v: false,
    }
}

#[test]
fn cached_span_bounds_enclosure_dense_samples_on_every_span() {
    for degree in 1..=3usize {
        for clamped in [false, true] {
            let s = surface(degree, clamped);
            s.validate().unwrap();
            let mut cache = SpanEnclosureCache::new(&s);
            let n = s.control_points.len();
            for span in degree..n {
                let (a, b) = (s.knots_u[span], s.knots_u[span + 1]);
                if a >= b {
                    continue;
                }
                for step in 0..6 {
                    let lo = step as f64 / 10.;
                    let hi = 1. - step as f64 / 10.;
                    let domain = [[a + lo * (b - a), a + hi * (b - a)]; 2];
                    // Reuse: the second identical query must not change bounds.
                    let first = cache.enclosure([span, span], domain).unwrap();
                    let second = cache.enclosure([span, span], domain).unwrap();
                    for axis in 0..3 {
                        assert_eq!(first[axis].lo.to_bits(), second[axis].lo.to_bits());
                        assert_eq!(first[axis].hi.to_bits(), second[axis].hi.to_bits());
                    }
                    for i in 0..=6 {
                        for j in 0..=6 {
                            let u = domain[0][0] + (domain[0][1] - domain[0][0]) * i as f64 / 6.;
                            let v = domain[1][0] + (domain[1][1] - domain[1][0]) * j as f64 / 6.;
                            let point = s.evaluate(u, v).unwrap().point;
                            for axis in 0..3 {
                                let slack = 1e-12 * point[axis].abs().max(1.);
                                assert!(
                                    first[axis].lo <= point[axis] + slack
                                        && point[axis] - slack <= first[axis].hi,
                                    "degree={degree} clamped={clamped} span={span} sample=({u},{v}) axis={axis}: {} not in {:?}",
                                    point[axis],
                                    first[axis]
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn cached_span_bounds_stay_consistent_with_reference_enclosure_on_span_bounds() {
    let s = surface(3, false);
    s.validate().unwrap();
    let mut cache = SpanEnclosureCache::new(&s);
    let span = 3usize;
    let domain = [[s.knots_u[span], s.knots_u[span + 1]]; 2];
    let reference = enclosure(&s, [span, span], domain).unwrap();
    let cached = cache.enclosure([span, span], domain).unwrap();
    for axis in 0..3 {
        assert!(cached[axis].lo.is_finite() && cached[axis].hi.is_finite());
        assert!(cached[axis].lo <= cached[axis].hi);
        // The converted Bernstein net and the blossom reference both enclose
        // the true image; verify they agree up to interval slack.
        let scale = reference[axis].hi.abs().max(reference[axis].lo.abs()).max(1.);
        assert!((cached[axis].lo - reference[axis].lo).abs() <= 0.5 * scale);
        assert!((cached[axis].hi - reference[axis].hi).abs() <= 0.5 * scale);
    }
}
