//! Finished arcs that something interrupts, edges that end at round walls, edges of a ring
//! cut off its middle, sharp corners and models of several bodies. The volumes come from
//! integrals over the section across the edge.
use brep_core::analysis::mass_properties;
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::{
    Model, boolean, cuboid, cylinder, extrude_polygon, sphere, torus, transform::affine,
};
use std::f64::consts::{PI, TAU};

type Point = [f64; 3];

fn at(m: &Model, d: Point) -> Model {
    let place = [
        [1., 0., 0., d[0]],
        [0., 1., 0., d[1]],
        [0., 0., 1., d[2]],
        [0., 0., 0., 1.],
    ];
    affine(m, place).unwrap()
}

/// A rod along x from x = `from`.
fn rod(r: f64, length: f64, [from, y, z]: Point) -> Model {
    let place = [
        [0., 0., 1., from],
        [1., 0., 0., y],
        [0., 1., 0., z],
        [0., 0., 0., 1.],
    ];
    affine(&cylinder(r, length).unwrap(), place).unwrap()
}

fn block(a: Point, b: Point) -> Model {
    cuboid(a, b).unwrap()
}

fn joined(a: &Model, b: &Model) -> Model {
    boolean(a, b, "union").unwrap()
}

fn without(a: &Model, b: &Model) -> Model {
    boolean(a, b, "difference").unwrap()
}

fn volume(m: &Model) -> f64 {
    mass_properties(m, 1e-7, 20_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn circle(r: f64, z: f64) -> impl Fn(Point) -> bool {
    move |p| near(p[2], z) && near(p[0].hypot(p[1]), r)
}

fn edges(m: &Model, holds: impl Fn(Point) -> bool) -> Vec<usize> {
    let on = |e: &usize| {
        let c = &m.edges[*e].curve;
        let [a, b] = c.domain();
        (0..=4).all(|i| {
            let p = c.evaluate(a + (b - a) * f64::from(i) / 4.).unwrap().point;
            holds([p[0], p[1], p[2]])
        })
    };
    let real = |e: &usize| !m.edges[*e].degenerate;
    (0..m.edges.len()).filter(real).filter(on).collect()
}

fn edges_at(m: &Model, p: Point) -> Vec<usize> {
    let here = |v: &usize| (0..3).all(|k| near(m.vertices[*v].point[k], p[k]));
    (0..m.edges.len())
        .filter(|&e| m.edges[e].vertices.iter().any(&here))
        .collect()
}

/// The integral of a function by Simpson's rule, denser towards both ends.
fn integral(a: f64, b: f64, f: impl Fn(f64) -> f64) -> f64 {
    const N: usize = 4000;
    let at = |i: usize| {
        let s = i as f64 / N as f64;
        let x = a + (b - a) * s * s * (3. - 2. * s);
        f(x) * 6. * s * (1. - s) * (b - a)
    };
    let inner: f64 = (1..N)
        .map(|i| at(i) * if i % 2 == 1 { 4. } else { 2. })
        .sum();
    (at(0) + inner + at(N)) / (3 * N) as f64
}

/// What a square corner loses at the depth `u` from where the new face starts.
fn loss(finish: Finish, u: f64) -> f64 {
    match finish {
        Finish::Round { radius_mm: r } => r - (r * r - u * u).max(0.).sqrt(),
        _ => u,
    }
}

fn both(size: f64) -> [Finish; 2] {
    [
        Finish::Bevel { distance_mm: size },
        Finish::Round { radius_mm: size },
    ]
}

#[track_caller]
fn check(m: &Model, chosen: &[usize], finish: Finish, want: f64) -> Model {
    let done = finish_edges(m, chosen, finish).unwrap();
    done.model.validate().unwrap();
    let got = volume(&done.model) - volume(m);
    assert!((got - want).abs() < 2e-5, "{finish:?}: {got} for {want}");
    done.model
}

#[test]
fn an_arc_with_an_opening_is_finished_up_to_its_walls() {
    let disc = cylinder(10., 8.).unwrap();
    // The angle that is missing at a radius.
    let keyway = |w: f64| move |r: f64| 2. * (w / r).asin();
    let quarter = |r: f64| (PI / 2.) - 2. * (2. / r).asin();
    let cases: [(Model, &dyn Fn(f64) -> f64); 3] = [
        (block([4., -1.5, -1.], [20., 1.5, 9.]), &keyway(1.5)),
        (block([4., -0.1, -1.], [20., 0.1, 9.]), &keyway(0.1)),
        (block([2., 2., -1.], [20., 20., 9.]), &quarter),
    ];
    for (tool, missing) in cases {
        let m = without(&disc, &tool);
        let rim = edges(&m, circle(10., 8.));
        for finish in both(1.) {
            let want = integral(0., 1., |u| {
                let r = 9. + u;
                r * (TAU - missing(r)) * loss(finish, u)
            });
            check(&m, &rim, finish, -want);
        }
    }
    // The rim of a bore with a keyway.
    let hub = without(
        &cylinder(20., 10.).unwrap(),
        &at(&cylinder(8., 12.).unwrap(), [0., 0., -1.]),
    );
    let hub = without(&hub, &block([0., -2., -1.], [11., 2., 11.]));
    let rim = edges(&hub, circle(8., 10.));
    for finish in both(1.) {
        let want = integral(0., 1., |u| {
            let r = 9. - u;
            r * (TAU - keyway(2.)(r)) * loss(finish, u)
        });
        check(&hub, &rim, finish, -want);
    }
}

#[test]
fn the_foot_of_a_boss_is_filled_up_to_a_rib() {
    let boss = joined(
        &block([-20., -20., 0.], [20., 20., 5.]),
        &cylinder(6., 10.).unwrap(),
    );
    for [low, high] in [[-1., 1.], [0., 2.], [3., 5.]] {
        let m = joined(&boss, &block([0., low, 2.], [15., high, 8.]));
        let foot = edges(&m, circle(6., 5.));
        for finish in both(1.) {
            let want = integral(0., 1., |u| {
                let r = 7. - u;
                r * (TAU - (high / r).asin() + (low / r).asin()) * loss(finish, u)
            });
            check(&m, &foot, finish, want);
        }
    }
}

#[test]
fn an_edge_ends_at_a_round_wall() {
    // A boss across the edge of a block, level with its top and higher.
    for height in [10., 20.] {
        let m = joined(
            &block([0.; 3], [30., 20., 10.]),
            &at(&cylinder(4., height).unwrap(), [15., 2., 0.]),
        );
        let top = edges(&m, |p| near(p[1], 0.) && near(p[2], 10.));
        for finish in both(3.) {
            let want = integral(0., 3., |u| {
                let y = 3. - u;
                let boss = 2. * (y - 2.).mul_add(-(y - 2.), 16.).sqrt();
                (30. - boss) * loss(finish, u)
            });
            check(&m, &top, finish, -want);
        }
    }
    // The foot of a web on a round flange, which ends at its outer wall.
    let web = boolean(
        &cylinder(20., 9.).unwrap(),
        &block([-30., -2., 3.], [30., 2., 9.]),
        "intersection",
    );
    let m = joined(&cylinder(20., 5.).unwrap(), &web.unwrap());
    let foot = edges(&m, |p| near(p[1], 2.) && near(p[2], 5.));
    for finish in both(1.) {
        let want = integral(0., 1., |u| {
            let y = 3. - u;
            2. * y.mul_add(-y, 400.).sqrt() * loss(finish, u)
        });
        check(&m, &foot, finish, want);
    }
}

#[test]
fn an_arc_that_is_shorter_than_its_size_is_finished() {
    for width in [0.2f64, 1., 3.] {
        let bar = block([0., -width / 2., -1.], [20., width / 2., 9.]);
        let m = boolean(&cylinder(10., 8.).unwrap(), &bar, "intersection").unwrap();
        let rim = edges(&m, circle(10., 8.));
        for finish in both(1.) {
            // Over the width, down from the arc.
            let want = integral(-width / 2., width / 2., |y| {
                integral(9., 10., |r| {
                    let x = r.mul_add(r, -y * y).sqrt();
                    r / x * loss(finish, r - 9.)
                })
            });
            check(&m, &rim, finish, -want);
        }
    }
}

#[test]
fn the_rims_of_a_ring_cut_off_its_middle_are_finished() {
    // From the outline of the section: the arc of the ring, the plane and the new face.
    let ring = torus(10., 4.).unwrap();
    let above = without(&ring, &block([-20., -20., 1.], [20., 20., 10.]));
    let below = without(&ring, &block([-20., -20., -10.], [20., 20., -2.]));
    let (top, foot) = (15f64.sqrt(), 12f64.sqrt());
    for (m, r, z, size, want) in [
        (&above, 10. + top, 1., 0.5, [-10.82329, -3.00559]),
        (&above, 10. + top, 1., 1., [-44.15806, -14.88588]),
        (&above, 10. - top, 1., 0.5, [-4.92922, -1.34813]),
        (&above, 10. - top, 1., 1., [-20.79533, -6.79558]),
        (&below, 10. + foot, -2., 0.9, [-32.29810, -4.98862]),
    ] {
        let rim = edges(m, circle(r, z));
        for (finish, want) in both(size).into_iter().zip(want) {
            check(m, &rim, finish, want);
        }
    }
}

#[test]
fn a_new_face_may_start_on_a_seam() {
    // A ball of radius 9 cut at 3 mm: the round of 3 mm touches it on its equator.
    let m = without(
        &sphere(9.).unwrap(),
        &block([-20., -20., 3.], [20., 20., 10.]),
    );
    let rim = edges(&m, circle(72f64.sqrt(), 3.));
    let inside = |z: f64| 9f64.mul_add(9., -z * z);
    let new = |z: f64| (6. + 3f64.mul_add(3., -z * z).max(0.).sqrt()).powi(2);
    let want = PI * integral(0., 3., |z| inside(z) - new(z));
    check(&m, &rim, both(3.)[1], -want);
}

#[test]
fn sharp_corners_get_a_ball() {
    // Counted from 3e8 points of the prism farther than the radius from its inside.
    for (degrees, size, want) in [
        (35f64, 1., 27.155),
        (58., 1., 18.319),
        (58., 2., 71.386),
        (61., 1., 17.709),
        (61., 2., 69.087),
        (120., 1., 13.065),
    ] {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let outline = [[0., 0.], [30., 0.], [30. * cos, 30. * sin]];
        let m = extrude_polygon(&outline, 0., 8.).unwrap();
        let chosen = edges_at(&m, [0., 0., 8.]);
        assert_eq!(chosen.len(), 3);
        let done = finish_edges(&m, &chosen, both(size)[1]).unwrap();
        let got = volume(&m) - volume(&done.model);
        assert!((got - want).abs() < 4e-3, "{degrees} {size}: {got}");
    }
}

#[test]
fn a_notch_sharper_than_sixty_degrees_is_rounded() {
    let outline = [
        [0., 0.],
        [40., 0.],
        [40., 20.],
        [24., 20.],
        [20., 10.],
        [16., 20.],
        [0., 20.],
    ];
    let m = extrude_polygon(&outline, 0., 8.).unwrap();
    let chosen = edges_at(&m, [20., 10., 8.]);
    let done = finish_edges(&m, &chosen, both(1.)[1]).unwrap();
    // The filled edge brings 10.477680, the round along the top takes 4.212994.
    let got = volume(&done.model) - volume(&m);
    assert!((got - 6.264686).abs() < 2e-5, "{got}");
}

#[test]
fn all_edges_of_a_grooved_block_are_beveled_at_once() {
    let m = without(
        &block([0.; 3], [40., 30., 12.]),
        &block([-1., 10., 4.], [41., 20., 20.]),
    );
    let done = finish_edges(&m, &edges(&m, |_| true), both(1.)[0]).unwrap();
    let got = volume(&done.model) - volume(&m);
    assert!((got + 170.93299).abs() < 2e-5, "{got}");
}

#[test]
fn an_edge_changes_its_own_body_only() {
    // A rod lies loosely in the bore beside the edge.
    let bored = without(
        &block([0.; 3], [30., 20., 10.]),
        &rod(1.5, 40., [-5., 2.5, 7.5]),
    );
    let pin = rod(1., 30., [0., 2.5, 7.5]);
    for m in [joined(&bored, &pin), joined(&pin, &bored)] {
        assert_eq!(m.bodies.len(), 2);
        let chosen = edges(&m, |p| near(p[1], 0.) && near(p[2], 10.));
        let done = finish_edges(&m, &chosen, both(5.)[0]).unwrap();
        assert_eq!(done.model.bodies.len(), 2);
        assert_eq!(done.runs[0].edges, chosen);
        // The bevel runs through the middle of the bore.
        let want = 30. * (12.5 - 0.5 * PI * 2.25);
        let got = volume(&done.model) - volume(&m);
        assert!((got + want).abs() < 1e-3, "{got}");
    }
    // A new face that brings material must not reach another body.
    let step = joined(
        &block([0.; 3], [20., 20., 5.]),
        &block([0.; 3], [10., 20., 15.]),
    );
    for (x, free) in [(12., false), (17., true)] {
        let m = joined(&step, &block([x, 5., 5.5], [x + 2., 15., 9.]));
        let chosen = edges(&m, |p| near(p[0], 10.) && near(p[2], 5.));
        let done = finish_edges(&m, &chosen, both(4.)[0]);
        match done {
            Ok(done) => {
                assert!(free);
                let got = volume(&done.model) - volume(&m);
                assert!((got - 160.).abs() < 1e-6, "{got}");
            }
            Err(e) => {
                assert!(!free, "{e:?}");
                assert_eq!(e.message, "The new face runs into another body");
                assert_eq!(brep_core::refusal::take_edges(&e).unwrap(), chosen);
            }
        }
    }
}

#[test]
fn an_edge_that_goes_on_from_two_others_is_named() {
    // Two of the three edges at a corner that turns inwards: once they are round, the
    // third goes on smoothly from them and becomes round as well.
    let outline = [
        [0., 0.],
        [20., 0.],
        [20., 10.],
        [10., 10.],
        [10., 20.],
        [0., 20.],
    ];
    let m = extrude_polygon(&outline, 0., 8.).unwrap();
    let all = edges_at(&m, [10., 10., 8.]);
    assert_eq!(all.len(), 3);
    let upright = |e: &usize| {
        let [a, b] = m.edges[*e].vertices.map(|v| m.vertices[v].point);
        !near(a[2], b[2])
    };
    for left_out in all.iter().filter(|e| !upright(e)) {
        let chosen: Vec<usize> = all.iter().copied().filter(|e| e != left_out).collect();
        let done = finish_edges(&m, &chosen, both(1.)[1]).unwrap();
        let mut named: Vec<usize> = done.runs.iter().flat_map(|r| r.edges.clone()).collect();
        named.sort_unstable();
        named.dedup();
        println!("chosen {chosen:?} named {named:?}");
        assert_eq!(named, all);
    }
}

#[test]
fn arcs_turn_around_an_inward_corner() {
    // Two discs side by side: the finish of each one goes on until it meets the other.
    // Summed over a grid of 1.5 um from the distances to both circles.
    let disc = cylinder(8., 6.).unwrap();
    let m = joined(&disc, &at(&disc, [10., 0., 0.]));
    let top = edges(&m, |p| near(p[2], 6.));
    for (finish, want) in both(1.).into_iter().zip([34.9838, 15.1488]) {
        let done = finish_edges(&m, &top, finish).unwrap();
        let got = volume(&m) - volume(&done.model);
        assert!((got - want).abs() < 1e-3, "{finish:?}: {got}");
    }
}
