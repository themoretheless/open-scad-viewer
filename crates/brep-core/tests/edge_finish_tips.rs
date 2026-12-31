//! Tips and pits where more than three planes meet.
use brep_core::analysis::mass_properties;
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::{Model, boolean, cuboid, transform::affine};
use std::f64::consts::PI;

type V3 = [f64; 3];
type Half = (V3, f64);

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn volume(m: &Model) -> f64 {
    let all = mass_properties(m, 1e-7, 20_000_000).unwrap();
    all.signed_volume_mm3
}

/// The half-spaces under a tip at height `h` over a convex outline.
fn halves(ring: &[[f64; 2]], tip: V3) -> Vec<Half> {
    let mut out = vec![([0., 0., -1.], 0.)];
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        let n = cross(
            [b[0] - a[0], b[1] - a[1], 0.],
            [tip[0] - a[0], tip[1] - a[1], tip[2]],
        );
        let n = n.map(|x| x / dot(n, n).sqrt());
        out.push((n, dot(n, tip)));
    }
    out
}

/// What of a large box lies in all half-spaces, each moved inwards.
fn body(halves: &[Half], inwards: f64) -> Model {
    let mut m = cuboid([-40.; 3], [40.; 3]).unwrap();
    let big = cuboid([-200., -200., 0.], [200.; 3]).unwrap();
    for (n, d) in halves {
        let side = if n[0].abs() < 0.5 {
            [1., 0., 0.]
        } else {
            [0., 1., 0.]
        };
        let u = cross(*n, side);
        let u = u.map(|x| x / dot(u, u).sqrt());
        let v = cross(*n, u);
        let place = std::array::from_fn(|i| match i {
            3 => [0., 0., 0., 1.],
            _ => [u[i], v[i], n[i], n[i] * (d - inwards)],
        });
        m = boolean(&m, &affine(&big, place).unwrap(), "difference").unwrap();
    }
    m
}

/// Volume of a body of planes whose edges are all rounded: the body that lies one radius
/// inside, grown by the radius.
fn rolled(halves: &[Half], r: f64) -> f64 {
    let inside = body(halves, r);
    let area = mass_properties(&inside, 1e-7, 20_000_000)
        .unwrap()
        .surface_area_mm2;
    let point = |v: usize| inside.vertices[v].point;
    let on = |p: V3| -> Vec<V3> {
        (halves.iter())
            .filter(|(n, d)| (dot(*n, p) - d + r).abs() < 1e-6)
            .map(|h| h.0)
            .collect()
    };
    let mut bend = 0.;
    for e in &inside.edges {
        let [a, b] = e.vertices.map(point);
        let way = [0, 1, 2].map(|i| b[i] - a[i]);
        let sides = on([0, 1, 2].map(|i| (a[i] + b[i]) / 2.));
        let [x, y] = sides[..] else {
            panic!("An edge has two sides")
        };
        bend += dot(way, way).sqrt() * dot(x, y).acos();
    }
    volume(&inside) + area * r + bend / 2. * r * r + 4. / 3. * PI * r.powi(3)
}

fn edges(m: &Model, holds: impl Fn(V3) -> bool) -> Vec<usize> {
    (0..m.edges.len())
        .filter(|&e| {
            !m.edges[e].degenerate
                && (m.edges[e].vertices.iter()).any(|v| holds(m.vertices[*v].point))
        })
        .collect()
}

#[track_caller]
fn finished(m: &Model, chosen: &[usize], finish: Finish) -> Model {
    let done = finish_edges(m, chosen, finish).unwrap().model;
    done.validate().unwrap();
    assert_eq!((done.bodies.len(), done.shells.len()), (1, 1));
    done
}

const ROUND: Finish = Finish::Round { radius_mm: 1. };
const OBLONG: [[f64; 2]; 4] = [[-9., -5.], [9., -5.], [9., 5.], [-9., 5.]];
const LOPSIDED: [[f64; 2]; 5] = [[-8., -6.], [7., -7.], [11., 2.], [2., 9.], [-9., 4.]];

#[test]
fn one_ball_or_several_under_a_tip() {
    let square = [[-7., -7.], [7., -7.], [7., 7.], [-7., 7.]];
    let tips: [(&[[f64; 2]], V3, usize); 3] = [
        (&square, [0., 0., 12.], 4),
        (&OBLONG, [0., 0., 12.], 4),
        (&LOPSIDED, [1., 0.5, 14.], 5),
    ];
    for (ring, tip, n) in tips {
        let all = halves(ring, tip);
        let m = body(&all, 0.);
        assert_eq!(edges(&m, |p| p[2] > 11.).len(), n);
        let done = finished(&m, &edges(&m, |_| true), ROUND);
        let (got, want) = (volume(&done), rolled(&all, 1.));
        assert!((got - want).abs() < 2e-3, "{got} instead of {want}");
    }
}

#[test]
fn bevels_and_single_rounds_go_past_a_tip() {
    let tip = [0., 0., 12.];
    let all = halves(&OBLONG, tip);
    let m = body(&all, 0.);
    let slanted = edges(&m, |p| p[2] > 11.);
    // The plane of a bevel takes the same from both faces of its edge.
    let bevel = |e: usize| -> Half {
        let ends = m.edges[e].vertices.map(|v| m.vertices[v].point);
        let far = if ends[0][2] > 11. { ends[1] } else { ends[0] };
        let sides: Vec<V3> = (all.iter())
            .filter(|(n, d)| ends.iter().all(|p| (dot(*n, *p) - d).abs() < 1e-6))
            .map(|h| h.0)
            .collect();
        let sum = [0, 1, 2].map(|i| sides[0][i] + sides[1][i]);
        let n = sum.map(|x| x / dot(sum, sum).sqrt());
        // One millimetre along a face goes down by the sine of its angle to the plane.
        let c = dot(n, sides[0]);
        (n, dot(n, far) - (1. - c * c).sqrt())
    };
    for count in [1, 2, 4] {
        let chosen = &slanted[..count];
        let done = finished(&m, chosen, Finish::Bevel { distance_mm: 1. });
        let mut cut = all.clone();
        cut.extend(chosen.iter().map(|e| bevel(*e)));
        let (got, want) = (volume(&done), volume(&body(&cut, 0.)));
        assert!(
            (got - want).abs() < 1e-5,
            "{count}: {got} instead of {want}"
        );
    }
    let one = finished(&m, &slanted[..1], ROUND);
    assert!(volume(&one) < volume(&m) - 1.);
    let two = finished(&m, &[slanted[0], slanted[1]], ROUND);
    assert!(volume(&two) < volume(&one) - 1.);
}

#[test]
fn a_pit_is_filled_around_its_edges() {
    let all = halves(&OBLONG, [0., 0., 12.]);
    let hill = body(&all, 0.);
    // The mirrored hill as a hole in a plate.
    let turn = [
        [1., 0., 0., 0.],
        [0., -1., 0., 0.],
        [0., 0., -1., 20.],
        [0., 0., 0., 1.],
    ];
    let plate = cuboid([-20., -15., 0.], [20., 15., 20.]).unwrap();
    let pit = boolean(&plate, &affine(&hill, turn).unwrap(), "difference").unwrap();
    let chosen = edges(&pit, |p| (p[2] - 8.).abs() < 1e-6);
    assert_eq!(chosen.len(), 4);
    let slanted = edges(&hill, |p| p[2] > 11.);
    for finish in [ROUND, Finish::Bevel { distance_mm: 1. }] {
        let filled = volume(&finished(&pit, &chosen, finish)) - volume(&pit);
        let taken = volume(&hill) - volume(&finished(&hill, &slanted, finish));
        // The rims of the pit and the foot of the hill end in the same plane.
        assert!((filled - taken).abs() < 2e-4, "{filled} instead of {taken}");
    }
}

/// A hip roof of 28 x 16 with slopes of 1 on its long sides and `end` on the short ones.
fn roof(end: f64, wall: f64) -> Vec<Half> {
    let plane = |n: V3, on: V3| {
        let n = n.map(|x| x / dot(n, n).sqrt());
        (n, dot(n, on))
    };
    let mut out = vec![
        ([0., 0., -1.], 0.),
        plane([0., 1., 1.], [0., 8., wall]),
        plane([0., -1., 1.], [0., -8., wall]),
        plane([end, 0., 1.], [14., 0., wall]),
        plane([-end, 0., 1.], [-14., 0., wall]),
    ];
    if wall > 0. {
        out.extend([
            ([1., 0., 0.], 14.),
            ([-1., 0., 0.], 14.),
            ([0., 1., 0.], 8.),
            ([0., -1., 0.], 8.),
        ]);
    }
    out
}

/// The ball under a corner stands level with it along an edge, or even behind it.
#[test]
fn a_ball_level_with_its_corner() {
    let kite = [[-8., 0.], [0., -3.], [12., 0.], [0., 3.]];
    let bodies = [
        (roof(1., 0.), 3.),
        (roof(1., 6.), 1.),
        (halves(&LOPSIDED, [7.9, 1., 6.]), 1.),
        (halves(&kite, [-7., 0., 8.]), 1.),
    ];
    for (i, (all, r)) in bodies.iter().enumerate() {
        let m = body(all, 0.);
        let done = finished(&m, &edges(&m, |_| true), Finish::Round { radius_mm: *r });
        let (got, want) = (volume(&done), rolled(all, *r));
        assert!((got - want).abs() < 1e-3, "{i}: {got} instead of {want}");
    }
}
