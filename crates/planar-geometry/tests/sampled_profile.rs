use planar_geometry::triangulation::{triangulate_profile, triangulate_sampled_profile};

fn circle(n: usize, radius: f64) -> Vec<[f64; 2]> {
    (0..n)
        .map(|i| {
            let (s, c) = (std::f64::consts::TAU * i as f64 / n as f64).sin_cos();
            [radius * c, radius * s]
        })
        .collect()
}

#[test]
fn dense_wire_keeps_its_hole_and_preserves_all_samples() {
    let outer = circle(5100, 2.);
    let holes = [circle(2077, 1.)];
    assert!(triangulate_profile(&outer, &holes).is_err());
    let fill = triangulate_sampled_profile(&outer, &holes, 8).unwrap();
    assert_eq!(fill.positions.len(), 7177);
    assert_eq!(fill.indices.len(), 3 * 7177);
    let mut area = 0.;
    for t in fill.indices.chunks_exact(3) {
        let [p, q, r] = [0, 1, 2].map(|i| fill.positions[t[i] as usize]);
        let a = (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
        assert!(a > 0.);
        area += 0.5 * a;
    }
    assert!((area - std::f64::consts::PI * 3.).abs() < 1e-5);
}
#[test]
fn sampled_wire_limits_and_invalid_rings_are_rejected() {
    let mut outer = circle(5000, 2.);
    for n in [0, 4097, usize::MAX] {
        assert!(triangulate_sampled_profile(&outer, &[], n).is_err());
    }
    assert!(triangulate_sampled_profile(&outer, &[circle(11385, 1.)], 8).is_err());
    outer.swap(4, 7);
    assert!(triangulate_sampled_profile(&outer, &[], 4).is_err());
    assert!(triangulate_sampled_profile(&outer, &[circle(5, 1.)], 1).is_err());
}
