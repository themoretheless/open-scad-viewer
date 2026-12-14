//! Cross-check local extraction against homogeneous de Boor triangles. These
//! cases do not share an endpoint-clamping implementation with extraction.
use nurbs_foundation::{curve::Curve, foundation::bezier_extraction::*, surface::Surface};

fn check_curve(curve: &Curve) {
    let dims = curve.control_points.len();
    let ops = extraction_operators(curve.degree, &curve.knots, dims).unwrap();
    let compact = local_operators(curve.degree, &curve.knots, dims).unwrap();
    let segments = extract_bezier_segments(curve).unwrap();
    assert_eq!(segments.len(), ops.len());
    assert_eq!(compact.len(), ops.len());
    assert_eq!(
        [
            segments.first().unwrap().domain[0],
            segments.last().unwrap().domain[1]
        ],
        curve.domain()
    );
    for ((e, op), block) in segments.iter().zip(ops).zip(compact) {
        let [a, b] = e.domain;
        assert_eq!([a, b], op.span);
        assert_eq!(op.span, block.span);
        for (r, local) in op.matrix.iter().zip(block.matrix) {
            assert!(r.iter().all(|&x| x >= 0.));
            assert!((r.iter().sum::<f64>() - 1.).abs() < 4e-15);
            assert_eq!(r.len(), dims);
            assert_eq!(&r[block.first..=block.first + curve.degree], local);
            assert!(
                r[..block.first]
                    .iter()
                    .chain(&r[block.first + curve.degree + 1..])
                    .all(|&v| v == 0.)
            );
        }
        for t in [0., 0.125, 0.375, 0.6875, 0.9375, 1.] {
            let u = a + (b - a) * t;
            let reference = curve.evaluate_de_boor(u).unwrap();
            for (expected, actual) in reference.iter().zip(e.evaluate(u).unwrap()) {
                assert!(
                    (expected - actual).abs() < 1e-13,
                    "degree {} at {}: {} != {}",
                    curve.degree,
                    u,
                    expected,
                    actual
                );
            }
        }
    }
    let [a, b] = curve.domain();
    let m = gauss_quadrature_over_curve(curve, 4, |u, _| (u - a).powi(3)).unwrap();
    let expected = (b - a).powi(4) / 4.;
    assert!((m - expected).abs() < 1e-13 * expected);
}

#[test]
fn unclamped_and_periodic_bases_all_degrees_and_maximum_control_count() {
    for p in 1..=25 {
        let spans = if [3, 25].contains(&p) { 256 - p } else { p + 4 };
        let mut c = Curve {
            degree: p,
            control_points: (0..spans + p)
                .map(|i| {
                    let t = (i % spans) as f64;
                    vec![t.cos(), t.sin()]
                })
                .collect(),
            knots: (0..=spans + 2 * p)
                .map(|i| -31. + 0.25 * i as f64)
                .collect(),
            weights: (0..spans + p)
                .map(|i| 0.25 + ((i % spans) % 7) as f64)
                .collect(),
            periodic: true,
        };
        check_curve(&c);
        c.periodic = false;
        c.control_points[0][1] = -2.;
        for (i, k) in c.knots.iter_mut().enumerate() {
            *k = 0.015625 * (i * i + i) as f64 + 0.0625;
        }
        check_curve(&c);
    }
}

#[test]
fn zero_length_spans_at_unclamped_domain_boundaries_are_inactive() {
    let c = Curve {
        degree: 3,
        knots: vec![-9., -7., -5., -1., -1., 0., 0., 0., 1., 2., 2., 3., 4., 5.],
        control_points: (0..10)
            .map(|j| vec![j as f64, (j as f64).sin(), 2.])
            .collect(),
        weights: vec![1.; 10],
        periodic: false,
    };
    check_curve(&c);
    let ops = local_operators(3, &c.knots, 10).unwrap();
    assert_eq!(ops.iter().map(|o| o.first).collect::<Vec<_>>(), [1, 4, 5]);
}

#[test]
fn supports_random_access_to_large_doubly_periodic_grids_without_materializing_all_cells() {
    let (n, p) = (110, 9);
    let knots = (0..=n + 2 * p).map(|i| 0.5 * i as f64).collect::<Vec<_>>();
    let s = Surface {
        degree_u: p,
        degree_v: p,
        periodic_u: true,
        periodic_v: true,
        knots_u: knots.clone(),
        knots_v: knots,
        control_points: (0..n + p)
            .map(|i| {
                (0..n + p)
                    .map(|j| {
                        let u = (i % n) as f64;
                        let v = (j % n) as f64;
                        vec![u.cos(), v.sin(), (u + v).sin()]
                    })
                    .collect()
            })
            .collect(),
        weights: (0..n + p)
            .map(|i| {
                (0..n + p)
                    .map(|j| 1. + ((i % n + j % n) % 7) as f64)
                    .collect()
            })
            .collect(),
    };
    assert!(extract_bezier_patches(&s).is_err());
    let grid = BezierGrid::new(&s).unwrap();
    assert_eq!(grid.operators().0.len(), n);
    assert!(grid.patch(n, 0).is_err());
    assert!(grid.patch(0, usize::MAX).is_err());
    for (i, j) in [(0, 0), (n - 1, 0), (0, n - 1), (n - 1, n - 1), (36, 71)] {
        let e = grid.patch(i, j).unwrap();
        let [a, b, c, d] = e.domain;
        for (u, v) in [(a, c), (a, d), (b, c), (b, d), ((a + b) * 0.5, c + 0.125)] {
            let reference = s.evaluate(u, v).unwrap().point;
            for (actual, expected) in e.evaluate(u, v).unwrap().into_iter().zip(reference) {
                assert!((actual - expected).abs() < 1e-13);
            }
        }
    }
}

#[test]
fn malformed_public_bezier_elements_return_typed_errors() {
    let e = BezierSegment {
        degree: usize::MAX,
        domain: [0., 1.],
        control_points: vec![],
        weights: vec![],
    };
    assert!(e.evaluate(0.5).is_err());
    let p = BezierPatch {
        degree_u: 1,
        degree_v: 1,
        domain: [0., 1., 0., 1.],
        control_points: vec![vec![]],
        weights: vec![vec![]],
    };
    assert!(p.evaluate(0., 0.).is_err());
}
