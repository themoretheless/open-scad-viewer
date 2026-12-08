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

#[test]
fn cached_rectangle_enclosure_covers_cells_across_knot_spans() {
    let s = surface(3, false);
    s.validate().unwrap();
    let mut cache = SpanEnclosureCache::new(&s);
    // Grid cells straddle the interior knot at 0.3 or 0.7 for several offsets.
    for offset in [0.0_f64, 0.05, 0.15, 0.25, 0.31, 0.45] {
        for segments in [4usize, 8] {
            let width = 1.0 / segments as f64;
            let lo = offset.min(1.0 - width);
            let domain = [[lo, lo + width], [lo, lo + width]];
            let bounds = cache.rectangle_enclosure(domain).unwrap();
            for i in 0..=8 {
                for j in 0..=8 {
                    let u = domain[0][0] + (domain[0][1] - domain[0][0]) * i as f64 / 8.;
                    let v = domain[1][0] + (domain[1][1] - domain[1][0]) * j as f64 / 8.;
                    let point = s.evaluate(u, v).unwrap().point;
                    for axis in 0..3 {
                        let slack = 1e-12 * point[axis].abs().max(1.);
                        assert!(
                            bounds[axis].lo <= point[axis] + slack
                                && point[axis] - slack <= bounds[axis].hi,
                            "offset={offset} segments={segments} sample=({u},{v}) axis={axis}: {} not in {:?}",
                            point[axis],
                            bounds[axis]
                        );
                    }
                }
            }
            // Reuse keeps the exact interval bits.
            let again = cache.rectangle_enclosure(domain).unwrap();
            for axis in 0..3 {
                assert_eq!(bounds[axis].lo.to_bits(), again[axis].lo.to_bits());
                assert_eq!(bounds[axis].hi.to_bits(), again[axis].hi.to_bits());
            }
        }
    }
    // A rectangle outside the natural domain is refused like `rectangle_bounds`.
    assert!(cache.rectangle_enclosure([[-0.1, 0.5], [0., 1.]]).is_err());
}

#[test]
fn span_net_arena_subdivision_bounds_enclosure_dense_samples() {
    use nurbs_foundation::distance::surface_distance::SpanNetArena;
    for degree in 1..=3usize {
        for clamped in [false, true] {
            let s = surface(degree, clamped);
            s.validate().unwrap();
            let mut arena = SpanNetArena::new(&s);
            let n = s.control_points.len();
            for span in degree..n {
                let (a, b) = (s.knots_u[span], s.knots_u[span + 1]);
                if a >= b {
                    continue;
                }
                // Breadth-first half splits along alternating axes, up to depth 3.
                let mut level = vec![(arena.root([span, span]).unwrap(), [a, b], [a, b])];
                for depth in 0..3 {
                    let mut next = Vec::new();
                    for (id, du, dv) in level {
                        let bounds = arena.bounds(id);
                        for axis in 0..3 {
                            assert!(bounds[axis][0] <= bounds[axis][1]);
                            assert!(bounds[axis][0].is_finite() && bounds[axis][1].is_finite());
                        }
                        for i in 0..=4 {
                            for j in 0..=4 {
                                let u = du[0] + (du[1] - du[0]) * i as f64 / 4.;
                                let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 4.;
                                let point = s.evaluate(u, v).unwrap().point;
                                for axis in 0..3 {
                                    let slack = 1e-12 * point[axis].abs().max(1.);
                                    assert!(
                                        bounds[axis][0] <= point[axis] + slack
                                            && point[axis] - slack <= bounds[axis][1],
                                        "degree={degree} clamped={clamped} span={span} depth={depth} sample=({u},{v}) axis={axis}: {} not in {:?}",
                                        point[axis],
                                        bounds[axis]
                                    );
                                }
                            }
                        }
                        let axis = depth % 2;
                        let (left, right) = arena.split(id, axis).unwrap();
                        if axis == 0 {
                            let mid = du[0] * 0.5 + du[1] * 0.5;
                            next.push((left, [du[0], mid], dv));
                            next.push((right, [mid, du[1]], dv));
                        } else {
                            let mid = dv[0] * 0.5 + dv[1] * 0.5;
                            next.push((left, du, [dv[0], mid]));
                            next.push((right, du, [mid, dv[1]]));
                        }
                    }
                    level = next;
                }
                for (id, _, _) in level {
                    arena.release(id);
                }
            }
        }
    }
}
