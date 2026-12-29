//! A corner with three different radii in two steps: the largest one first, then the arc it
//! leaves with a radius that goes from the second to the third.
use brep_core::analysis::mass_properties;
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::{Model, cuboid};
use std::f64::consts::PI;

fn volume(m: &Model) -> f64 {
    let found = mass_properties(m, 1e-7, 20_000_000).unwrap();
    found.signed_volume_mm3
}

/// The edge with a point on it.
fn through(m: &Model, p: [f64; 3]) -> usize {
    let gap = |e: usize| {
        let curve = &m.edges[e].curve;
        let [a, b] = curve.domain();
        (0..=400)
            .map(|i| {
                let t = (a + (b - a) * f64::from(i) / 400.).min(b);
                let q = curve.evaluate(t).unwrap().point;
                (0..3).map(|k| (p[k] - q[k]).powi(2)).sum::<f64>()
            })
            .fold(f64::INFINITY, f64::min)
    };
    (0..m.edges.len())
        .min_by(|&a, &b| gap(a).total_cmp(&gap(b)))
        .unwrap()
}

/// `p` and `q` are the radii along x and along y, `r` the one of the upright edge.
fn corner(p: f64, q: f64, r: f64) -> Model {
    let block = cuboid([0.; 3], [40., 30., 20.]).unwrap();
    let upright = through(&block, [40., 30., 10.]);
    let first = finish_edges(&block, &[upright], Finish::Round { radius_mm: r })
        .unwrap()
        .model;
    let c = r * (1. - 0.5f64.sqrt());
    let arc = through(&first, [40. - c, 30. - c, 20.]);
    // The arc starts at the edge along x or at the one along y.
    let start = first.vertices[first.edges[arc].vertices[0]].point;
    let (from_mm, to_mm) = if (start[1] - 30.).abs() < 1e-6 {
        (p, q)
    } else {
        (q, p)
    };
    finish_edges(&first, &[arc], Finish::Taper { from_mm, to_mm })
        .unwrap()
        .model
}

#[test]
fn three_radii_at_one_corner() {
    for [p, q, r] in [[2., 3., 5.], [3., 1., 4.], [1., 2.5, 8.]] {
        let m = corner(p, q, r);
        // Both edges keep their radius up to the arc; the arc lies between them.
        let side = 1. - 0.25 * PI;
        let straight = side * (p * p * (40. - r) + q * q * (30. - r));
        let upright = side * r * r * 20.;
        let left = 24_000. - upright - straight - volume(&m);
        let arc = |s: f64| side * s * s * 0.5 * PI * r;
        assert!(left > 0.7 * arc(p.min(q)) && left < arc(p.max(q)), "{left}");
    }
}
