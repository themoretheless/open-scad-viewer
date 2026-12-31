#![cfg(feature = "codec")]
//! Another radius for rounds that are in the body already: the result is the body that
//! would have been rounded so in the first place.
use brep_core::analysis::mass_properties;
use brep_core::direct_edit::resize_rounds;
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::{Model, boolean, cuboid, cylinder, extrude_polygon, transform};
use nurbs_core::foundation::guards::Budget;
use std::f64::consts::PI;

type V3 = [f64; 3];

fn budget() -> Budget {
    Budget::new(200_000_000, 8, u64::MAX).unwrap()
}

fn volume(m: &Model) -> f64 {
    let all = mass_properties(m, 1e-8, 20_000_000).unwrap();
    all.signed_volume_mm3
}

fn edges(m: &Model, holds: impl Fn(V3) -> bool) -> Vec<usize> {
    (0..m.edges.len())
        .filter(|&e| {
            !m.edges[e].degenerate
                && (m.edges[e].vertices.iter()).all(|v| holds(m.vertices[*v].point))
        })
        .collect()
}

fn round(m: &Model, chosen: &[usize], radius_mm: f64) -> Model {
    finish_edges(m, chosen, Finish::Round { radius_mm })
        .unwrap()
        .model
}

/// The face through a point.
fn face_at(m: &Model, p: V3) -> usize {
    let far = |f: usize| {
        let s = &m.faces[f].surface;
        let [a, b, c, d] = [
            s.knots_u[0],
            s.knots_u[s.knots_u.len() - 1],
            s.knots_v[0],
            s.knots_v[s.knots_v.len() - 1],
        ];
        let mut best = f64::INFINITY;
        for i in 0..=40 {
            for k in 0..=40 {
                let at = |a: f64, b: f64, i: i32| a + (b - a) * f64::from(i) / 40.;
                let q = s.evaluate(at(a, b, i), at(c, d, k)).unwrap().point;
                best = best.min((0..3).map(|x| (q[x] - p[x]).powi(2)).sum::<f64>().sqrt());
            }
        }
        best
    };
    (0..m.faces.len())
        .min_by(|a, b| far(*a).total_cmp(&far(*b)))
        .unwrap()
}

#[track_caller]
fn same(got: &Model, want: &Model) {
    assert_eq!(got.bodies.len(), 1);
    assert_eq!(got.faces.len(), want.faces.len());
    let (a, b) = (volume(got), volume(want));
    assert!((a - b).abs() < 1e-5 * b, "{a} instead of {b}");
}

const CUT: f64 = 1. - PI / 4.;

#[test]
fn one_round_between_two_ends() {
    let block = cuboid([0.; 3], [20., 12., 8.]).unwrap();
    let edge = edges(&block, |p| p[1] == 0. && p[2] == 8.);
    let m = round(&block, &edge, 2.);
    let face = face_at(&m, [10., 2. - 2f64.sqrt(), 6. + 2f64.sqrt()]);
    for r in [0.5, 1., 3., 7.5] {
        let done = resize_rounds(&m, &[face], Some(r), true, &budget()).unwrap();
        assert_eq!((done.edges, done.kept_edges), (1, 0));
        assert!((done.radius_mm[0] - 2.).abs() < 1e-9);
        assert_eq!(done.model.faces.len(), 7);
        let want = 1920. - CUT * r * r * 20.;
        assert!((volume(&done.model) - want).abs() < 1e-5);
    }
    let sharp = resize_rounds(&m, &[face], None, true, &budget()).unwrap();
    assert!((volume(&sharp.model) - 1920.).abs() < 1e-6);
    let wide = resize_rounds(&m, &[face], Some(30.), true, &budget());
    assert!(wide.is_err());
    let flat = face_at(&m, [10., 12., 4.]);
    let error = resize_rounds(&m, &[flat], Some(1.), true, &budget())
        .err()
        .unwrap();
    assert!(error.message.contains("is no round"), "{}", error.message);
}

#[test]
fn balls_go_with_their_edges() {
    let block = cuboid([0.; 3], [20., 12., 8.]).unwrap();
    let all = edges(&block, |_| true);
    let m = round(&block, &all, 1.);
    let d = 1. - 0.5f64.sqrt();
    let face = face_at(&m, [10., d, 8. - d]);
    let done = resize_rounds(&m, &[face], Some(2.), true, &budget()).unwrap();
    assert_eq!((done.edges, done.kept_edges), (12, 0));
    same(&done.model, &round(&block, &all, 2.));
    // Three edges of one corner, and only one of them changes.
    let three = [
        edges(&block, |p| p[0] == 0. && p[1] == 0.),
        edges(&block, |p| p[1] == 0. && p[2] == 0.),
        edges(&block, |p| p[0] == 0. && p[2] == 0.),
    ]
    .concat();
    let m = round(&block, &three, 1.);
    let face = face_at(&m, [10., d, d]);
    let done = resize_rounds(&m, &[face], Some(2.), false, &budget()).unwrap();
    assert_eq!((done.edges, done.kept_edges), (1, 2));
    assert!(volume(&done.model) < volume(&m) - 1.);
    let sharp = resize_rounds(&m, &[face], None, true, &budget()).unwrap();
    assert!((volume(&sharp.model) - 1920.).abs() < 1e-6);
}

#[test]
fn a_round_that_rolls_over_the_end_is_put_back() {
    let block = cuboid([0.; 3], [20., 12., 8.]).unwrap();
    let upright = edges(&block, |p| p[0] == 0. && p[1] == 0.);
    let top = |m: &Model| edges(m, |p| (p[2] - 8.).abs() < 1e-9);
    let made = |r: f64| {
        let m = round(&block, &upright, r);
        round(&m, &top(&m), 1.)
    };
    let m = made(3.);
    let d = 3. * (1. - 0.5f64.sqrt());
    let face = face_at(&m, [d, d, 3.]);
    for r in [2., 4.] {
        let done = resize_rounds(&m, &[face], Some(r), true, &budget()).unwrap();
        assert_eq!(done.edges, 1);
        same(&done.model, &made(r));
    }
    // The top round itself, also over the arc.
    let e = 1. - 0.5f64.sqrt();
    let face = face_at(&m, [10., e, 8. - e]);
    let done = resize_rounds(&m, &[face], Some(2.), true, &budget()).unwrap();
    let bare = round(&block, &upright, 3.);
    same(&done.model, &round(&bare, &top(&bare), 2.));
}

#[test]
fn an_inner_corner_and_a_slanted_body() {
    let l = [
        [0., 0.],
        [20., 0.],
        [24., 10.],
        [10., 10.],
        [10., 20.],
        [0., 20.],
    ];
    let m = extrude_polygon(&l, 0., 12.).unwrap();
    let chosen = edges(&m, |p| {
        (p[0] - 10.).abs() < 1e-9 && (p[1] - 10.).abs() < 1e-9
    });
    let made = |r: f64| round(&m, &chosen, r);
    let had = made(2.);
    let d = 2. * (1. - 0.5f64.sqrt());
    let face = face_at(&had, [10. + d, 10. + d, 6.]);
    let done = resize_rounds(&had, &[face], Some(3.), true, &budget()).unwrap();
    same(&done.model, &made(3.));
}

#[test]
fn a_ring_around_a_shaft() {
    let shaft = cylinder(6., 10.).unwrap();
    let rim = edges(&shaft, |p| (p[2] - 10.).abs() < 1e-9);
    let made = |r: f64| round(&shaft, &rim, r);
    let had = made(1.);
    let d = 1. - 0.5f64.sqrt();
    let face = face_at(&had, [6. - d, 0., 10. - d]);
    for r in [0.4, 2.5] {
        let done = resize_rounds(&had, &[face], Some(r), true, &budget()).unwrap();
        same(&done.model, &made(r));
    }
}

#[test]
fn walls_that_go_on_in_an_arc() {
    // A plate with a bulge: its straight side goes on smoothly in an arc.
    let block = cuboid([0.; 3], [20., 12., 8.]).unwrap();
    let upright = edges(&block, |p| p[0] == 0. && p[1] == 0.);
    let m = round(&block, &upright, 3.);
    let top = edges(&m, |p| (p[2] - 8.).abs() < 1e-9);
    let had = round(&m, &top, 1.);
    let d = 1. - 0.5f64.sqrt();
    // Sharp corners join all rounds of the top.
    let face = face_at(&had, [10., d, 8. - d]);
    let done = resize_rounds(&had, &[face], Some(0.5), true, &budget()).unwrap();
    assert_eq!((done.edges, done.kept_edges), (5, 0));
    same(&done.model, &round(&m, &top, 0.5));
    // Alone the smooth chain would go on around the end of the wider round and down the
    // upright edge there.
    let alone = resize_rounds(&had, &[face], Some(0.5), false, &budget());
    let error = alone.err().unwrap();
    assert!(error.message.contains("sharp now"), "{}", error.message);
}

fn sweep(m: &Model, faces: std::ops::Range<usize>, radius: Option<f64>, want: f64) {
    for f in faces {
        let done = resize_rounds(m, &[f], radius, true, &budget()).unwrap();
        let got = volume(&done.model);
        assert!(
            (got - want).abs() < 1e-5,
            "face {f}: {got} instead of {want}"
        );
    }
}

/// An L with a round top, whose strips and balls are cut at the inner corner.
#[test]
fn rounds_that_corners_have_split() {
    let ring = [
        [0., 0.],
        [30., 0.],
        [30., 5.],
        [5., 5.],
        [5., 20.],
        [0., 20.],
    ];
    let bar = extrude_polygon(&ring, 0., 10.).unwrap();
    let top = edges(&bar, |p| p[2] == 10.);
    let m = round(&bar, &top, 1.);
    let split = m.faces.len();
    sweep(&m, 8..split, None, 2250.);
    let half = volume(&round(&bar, &top, 0.5));
    sweep(&m, split - 1..split, Some(0.5), half);
    // All edges of a prism with slanted corners: any part of its rounds may be chosen.
    let ring = [[0., 0.], [20., 0.], [26., 12.], [-4., 12.]];
    let prism = extrude_polygon(&ring, 0., 8.).unwrap();
    let all = edges(&prism, |_| true);
    let m = round(&prism, &all, 1.);
    let half = volume(&round(&prism, &all, 0.5));
    for f in [6, 11, 18, 22] {
        sweep(&m, f..f + 1, Some(0.5), half);
    }
}

/// The rim of a shaft with a flat goes over two faces of one cylinder.
#[test]
fn a_rim_along_two_faces_of_one_wall() {
    let flat = cuboid([-10., 4., -1.], [10., 10., 11.]).unwrap();
    let shaft = boolean(&cylinder(6., 10.).unwrap(), &flat, "difference").unwrap();
    let rim = edges(&shaft, |p| (p[2] - 10.).abs() < 1e-9);
    let rim: Vec<usize> = (rim.into_iter())
        .filter(|&e| shaft.edges[e].curve.degree > 1)
        .collect();
    let m = round(&shaft, &rim, 1.);
    let chosen = m.faces.len() - 2;
    sweep(&m, chosen..chosen + 1, None, volume(&shaft));
    let half = volume(&round(&shaft, &rim, 0.5));
    sweep(&m, chosen..chosen + 1, Some(0.5), half);
}

/// A rim that is wider than the rounds of the upright edges below it.
#[test]
fn a_wide_rim_over_narrow_corners() {
    let block = cuboid([0.; 3], [20., 12., 8.]).unwrap();
    let upright = edges(&block, |p| p[0] % 20. == 0. && p[1] % 12. == 0.);
    let upright: Vec<usize> = (upright.into_iter())
        .filter(|&e| {
            let [a, b] = block.edges[e].vertices.map(|v| block.vertices[v].point);
            a[2] != b[2]
        })
        .collect();
    let post = round(&block, &upright, 2.);
    let rim = edges(&post, |p| p[2] == 8.);
    for r in [1., 1.5] {
        let m = round(&post, &rim, r);
        let last = m.faces.len() - 1;
        let half = volume(&round(&post, &rim, 0.5));
        sweep(&m, last..last + 1, Some(0.5), half);
    }
}

fn refusal(m: &Model, face: usize, radius: Option<f64>) -> String {
    let error = resize_rounds(m, &[face], radius, true, &budget()).err();
    error.unwrap().message
}

/// Both rounds of a bent sheet turn around one axis. Its sharp inner corner would lie
/// outside of the outer round, but the inner round only gets a little smaller.
#[test]
fn a_thin_bend_keeps_its_wall() {
    let ring = [
        [0., 0.],
        [30., 0.],
        [30., 2.],
        [2., 2.],
        [2., 30.],
        [0., 30.],
    ];
    let bar = extrude_polygon(&ring, 0., 10.).unwrap();
    let bar = round(&bar, &edges(&bar, |p| p[0] == 2. && p[1] == 2.), 6.);
    let bent = round(&bar, &edges(&bar, |p| p[0] == 0. && p[1] == 0.), 8.);
    let d = 8. - 6. * 0.5f64.sqrt();
    let face = face_at(&bent, [d, d, 5.]);
    for r in [5., 7., 4.9] {
        let done = resize_rounds(&bent, &[face], Some(r), true, &budget()).unwrap();
        let want = 10. * (116. - CUT * 64. + CUT * r * r);
        assert!((volume(&done.model) - want).abs() < 1e-4);
    }
    for r in [None, Some(1.)] {
        let text = refusal(&bent, face, r);
        assert!(text.contains("Another part of the body"), "{text}");
    }
}

/// Walls do not grow through what stands beside the round, and a cavity is not lost.
#[test]
fn something_else_stands_in_the_way() {
    let at = |m: &Model, d: V3| {
        let row = |k: usize| std::array::from_fn(|i| if i == k { 1. } else { 0. });
        let mut place: [[f64; 4]; 4] = std::array::from_fn(row);
        (0..3).for_each(|k| place[k][3] = d[k]);
        transform::affine(m, place).unwrap()
    };
    let floor = cuboid([-10., -10., -3.], [30., 20., 0.]).unwrap();
    let step = cuboid([0.; 3], [20., 12., 8.]).unwrap();
    let body = boolean(&floor, &step, "union").unwrap();
    let edge = edges(&body, |p| p[0].abs() + p[1].abs() < 1e-9 && p[2] > -0.1);
    let post = at(&cylinder(0.2, 6.).unwrap(), [0.4, 0.4, -1.]);
    let m = boolean(&round(&body, &edge, 4.), &post, "union").unwrap();
    let d = 4. * (1. - 0.5f64.sqrt());
    let face = face_at(&m, [d, d, 7.]);
    for r in [None, Some(3.)] {
        let text = refusal(&m, face, r);
        assert!(text.contains("Another part of the body"), "{text}");
    }
    let ring = [
        [0., 0.],
        [30., 0.],
        [30., 5.],
        [5., 5.],
        [5., 20.],
        [0., 20.],
    ];
    let bar = extrude_polygon(&ring, 0., 10.).unwrap();
    let edge = edges(&bar, |p| p[0] == 5. && p[1] == 5.);
    let filled = round(&bar, &edge, 6.);
    let d = 11. - 6. * 0.5f64.sqrt();
    let hollow = cuboid([5.3, 5.3, 3.], [6., 6., 6.]).unwrap();
    let bore = at(&cylinder(0.3, 12.).unwrap(), [5.6, 5.6, -1.]);
    for tool in [hollow, bore] {
        let m = boolean(&filled, &tool, "difference").unwrap();
        let text = refusal(&m, face_at(&m, [d, d, 5.]), None);
        assert!(text.contains("Another part of the body"), "{text}");
    }
}
