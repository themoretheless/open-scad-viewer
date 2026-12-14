use nurbs_core::{surface::Surface, surface_injectivity::certify_chart};

/// Cross-sections are strictly ordered by x-y on every Bezier span after
/// fixing z. No coordinate-wise derivative lower bound holds at all ends.
fn strips() -> Surface {
    let r = [0., 0., 1., 2., 2.];
    Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![-2., -2., -2., 0., 0., 3., 3., 3.],
        knots_v: vec![4., 4., 4., 6., 6., 6.],
        control_points: (0..5)
            .map(|i| {
                (0..3)
                    .map(|j| {
                        let d = (i * j) as f64;
                        let t = [0., 0., 1.][j];
                        vec![r[i] * (1. + t) + d, d, t]
                    })
                    .collect()
            })
            .collect(),
        weights: [1., 0.5, 1., 0.75, 1.]
            .into_iter()
            .map(|w| vec![w, w * 2., w * 0.5])
            .collect(),
        periodic_u: false,
        periodic_v: false,
    }
}

#[test]
fn ordered_rational_fibers_admit_stationary_but_injective_clamped_strips() {
    let s = strips();
    s.validate().unwrap();
    let r = certify_chart(&s, 100_000).unwrap();
    assert!(r.proven, "{r:?}");
    assert!(r.spans <= 100_000);
    let limited = certify_chart(&s, 1).unwrap();
    assert!(!limited.proven && limited.spans <= 1, "{limited:?}");
}

#[test]
fn returning_onto_a_previous_fiber_cannot_pass_a_piecewise_orientation_test() {
    let mut s = strips();
    for i in [3usize, 4] {
        s.control_points[i] = s.control_points[4 - i].clone();
        s.weights[i] = s.weights[4 - i].clone();
    }
    assert_eq!(
        s.evaluate(-2., 4.5).unwrap().point,
        s.evaluate(3., 4.5).unwrap().point
    );
    let r = certify_chart(&s, 100_000).unwrap();
    assert!(!r.proven, "{r:?}");
}

#[test]
fn each_span_needs_strict_progress_including_the_endpoint_fibers() {
    let mut s = strips();
    for i in [3usize, 4] {
        s.control_points[i][0] = s.control_points[2][0].clone();
    }
    assert_eq!(
        s.evaluate(0., 4.).unwrap().point,
        s.evaluate(3., 4.).unwrap().point
    );
    let r = certify_chart(&s, 100_000).unwrap();
    assert!(!r.proven, "{r:?}");
}
