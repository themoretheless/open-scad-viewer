//! Rounded and beveled edges that meet other faces, openings and each other: every volume
//! is known from the outline alone.
use brep_core::analysis::mass_properties;
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::{Model, boolean, cuboid, cylinder, extrude_polygon, transform::affine};
use std::f64::consts::PI;

type Point = [f64; 3];

const L: [[f64; 2]; 6] = [
    [0., 0.],
    [20., 0.],
    [20., 10.],
    [10., 10.],
    [10., 20.],
    [0., 20.],
];

fn bevel(size: f64) -> Finish {
    Finish::Bevel { distance_mm: size }
}

fn round(size: f64) -> Finish {
    Finish::Round { radius_mm: size }
}

fn at(m: &Model, d: Point) -> Model {
    let place = [
        [1., 0., 0., d[0]],
        [0., 1., 0., d[1]],
        [0., 0., 1., d[2]],
        [0., 0., 0., 1.],
    ];
    affine(m, place).unwrap()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn joined(a: &Model, b: &Model) -> Model {
    boolean(a, b, "union").unwrap()
}

fn without(a: &Model, b: &Model) -> Model {
    boolean(a, b, "difference").unwrap()
}

/// Edges that hold everywhere, but not the seams inside of a round face.
fn edges(m: &Model, holds: impl Fn(Point) -> bool) -> Vec<usize> {
    let on = |e: usize| {
        let c = &m.edges[e].curve;
        let [a, b] = c.domain();
        (0..=4).all(|i| {
            let p = c.evaluate(a + (b - a) * f64::from(i) / 4.).unwrap().point;
            holds([p[0], p[1], p[2]])
        })
    };
    let flat = |f: usize| m.faces[f].surface.degree_u == 1 && m.faces[f].surface.degree_v == 1;
    let beside = |e: usize| {
        (0..m.faces.len()).any(|f| {
            let face = &m.faces[f];
            flat(f)
                && (std::iter::once(&face.outer).chain(&face.holes))
                    .any(|w| m.loops[*w].coedges.iter().any(|c| c.edge == e))
        })
    };
    (0..m.edges.len())
        .filter(|&e| !m.edges[e].degenerate && on(e) && beside(e))
        .collect()
}

#[track_caller]
fn check(m: &Model, chosen: &[usize], finish: Finish, change: f64, more_faces: usize) {
    let done = finish_edges(m, chosen, finish).unwrap();
    done.model.validate().unwrap();
    let volume = |m: &Model| (mass_properties(m, 1e-7, 20_000_000).unwrap()).signed_volume_mm3;
    let got = volume(&done.model) - volume(m);
    assert!((got - change).abs() < 2e-4, "{got} instead of {change}");
    assert_eq!(done.model.faces.len(), m.faces.len() + more_faces);
    assert_eq!(done.model.shells.len(), 1);
    let named: Vec<usize> = done.runs.iter().flat_map(|r| r.edges.clone()).collect();
    assert!(named.iter().all(|e| *e < m.edges.len()));
    assert!(chosen.iter().all(|e| named.contains(e)));
}

#[track_caller]
fn refuses(m: &Model, chosen: &[usize], finish: Finish, words: &str) {
    let error = finish_edges(m, chosen, finish).err().unwrap();
    assert!(error.message.contains(words), "{}", error.message);
}

/// Volume of a prism whose edges are all rounded, from the outline that lies one radius
/// inside: a slice at any height is that outline grown by a part of the radius.
fn rolled(area: f64, length: f64, height: f64, r: f64) -> f64 {
    (area + length * r + PI * r * r) * (height - 2. * r)
        + 2. * (area * r + length * PI / 4. * r * r + 2. * PI / 3. * r * r * r)
}

#[test]
fn edges_turn_around_an_inward_corner() {
    let l = extrude_polygon(&L, 0., 8.).unwrap();
    let top = edges(&l, |p| near(p[2], 8.));
    check(&l, &top, bevel(1.), -116. / 3., 6);
    check(&l, &top, round(1.), -16.784_67, 8);
    let beside = |p: Point| (near(p[1], 10.) && p[0] > 9.9) || (near(p[0], 10.) && p[1] > 9.9);
    let two = edges(&l, |p| near(p[2], 8.) && beside(p));
    check(&l, &two, bevel(1.), -31. / 3., 2);
    check(&l, &two, round(1.), -4.387_91, 4);
    let block = cuboid([0.; 3], [30., 20., 12.]).unwrap();
    let pocket = without(&block, &cuboid([5., 5., 4.], [25., 15., 20.]).unwrap());
    let hole = |p: Point| p[0] > 4.9 && p[0] < 25.1 && p[1] > 4.9 && p[1] < 15.1;
    let rim = edges(&pocket, |p| near(p[2], 12.) && hole(p));
    check(&pocket, &rim, bevel(1.), -94. / 3., 4);
    let foot = cuboid([0.; 3], [30., 30., 5.]).unwrap();
    let boss = joined(&foot, &cuboid([10., 10., 2.], [20., 20., 15.]).unwrap());
    let middle = |p: Point| p[0] > 9.9 && p[0] < 20.1 && p[1] > 9.9 && p[1] < 20.1;
    let foot = edges(&boss, |p| near(p[2], 5.) && middle(p));
    check(&boss, &foot, bevel(1.), 64. / 3., 4);
}

#[test]
fn outer_and_inner_edges_of_one_corner_follow_each_other() {
    let l = extrude_polygon(&L, 0., 8.).unwrap();
    let all = edges(&l, |_| true);
    let square = 4. - PI;
    let want = rolled(224. + square, 72. - square, 8., 1.) - 2400.;
    check(&l, &all, round(1.), want, 30);
    check(&l, &all, bevel(1.), -88.466_50, 20);
    let block = cuboid([0.; 3], [30., 20., 12.]).unwrap();
    let pocket = without(&block, &cuboid([5., 5., 4.], [25., 15., 20.]).unwrap());
    let hole = |p: Point| p[0] > 4.9 && p[0] < 25.1 && p[1] > 4.9 && p[1] < 15.1;
    check(&pocket, &edges(&pocket, hole), round(1.), 6.264_89, 20);
    let foot = cuboid([0.; 3], [20., 20., 6.]).unwrap();
    let step = joined(&foot, &cuboid([0., 0., 3.], [10., 10., 14.]).unwrap());
    // 236 mm of outer and 20 mm of inner edges, eleven outer corners and two mixed ones.
    check(&step, &edges(&step, |_| true), round(1.), -44.495_74, 35);
}

#[test]
fn a_tool_ends_at_the_face_that_ends_the_edge() {
    let slot = [
        [0., 0.],
        [19., 0.],
        [29., 10.],
        [29.8, 10.],
        [19.8, 0.],
        [40., 0.],
        [40., 20.],
        [0., 20.],
    ];
    let slot = extrude_polygon(&slot, 0., 10.).unwrap();
    let edge = edges(&slot, |p| near(p[2], 10.) && near(p[1], 0.) && p[0] < 19.1);
    check(&slot, &edge, bevel(1.), -29. / 3., 1);
    check(&slot, &edge, round(1.), -4.125_37, 1);
    let floor = cuboid([0.; 3], [30., 20., 2.]).unwrap();
    let floor = joined(&floor, &cuboid([0., 18., 1.], [30., 20., 10.]).unwrap());
    let wall = [[5., 0.], [5.6, 0.], [25.6, 20.], [25., 20.]];
    let thin = joined(&floor, &extrude_polygon(&wall, 1., 10.).unwrap());
    let foot = |p: Point| near(p[2], 2.) && near(p[1], 18.);
    let left = edges(&thin, |p| foot(p) && p[0] < 23.1);
    check(&thin, &left, bevel(1.), 34. / 3., 1);
    check(&thin, &left, round(1.), 4.887_91, 1);
    let right = edges(&thin, |p| foot(p) && p[0] > 23.5);
    check(&thin, &right, bevel(1.), 3.366_67, 1);
    check(&thin, &right, round(1.), 1.421_39, 1);
    let block = cuboid([0.; 3], [20., 20., 10.]).unwrap();
    for (r, finish, change) in [
        (5., bevel(4.), -42.301_91),
        (5., round(4.), -17.659_30),
        (4., bevel(3.), -27.900_54),
        (1.2, bevel(1.), -4.437_77),
    ] {
        let bore = at(&cylinder(r, 20.).unwrap(), [0., 10., -5.]);
        let bored = without(&block, &bore);
        let edge = edges(&bored, |p| near(p[2], 10.) && near(p[0], 0.) && p[1] < 10.);
        check(&bored, &edge, finish, change, 1);
    }
    let post = joined(&floor, &at(&cylinder(1.2, 20.).unwrap(), [15., 18., 1.]));
    let edge = edges(&post, |p| foot(p) && p[0] < 14.);
    check(&post, &edge, bevel(1.), 6.937_77, 1);
}

#[test]
fn all_edges_of_a_body_with_a_round_side() {
    let round_part = cylinder(10., 10.).unwrap();
    let quarter = cuboid([0., 0., -1.], [19., 19., 11.]).unwrap();
    let quarter = boolean(&round_part, &quarter, "intersection").unwrap();
    check(
        &quarter,
        &edges(&quarter, |_| true),
        round(1.),
        -21.344_30,
        19,
    );
    let half = without(
        &round_part,
        &cuboid([-19., 0., -1.], [19., 19., 11.]).unwrap(),
    );
    // The part of a disk of radius nine below the line at one.
    let (sine, side) = (1f64 / 9., 80f64.sqrt());
    let angle = PI - 2. * sine.asin();
    let (area, length) = (40.5 * angle - side, 9. * angle + 2. * side);
    let want = rolled(area, length, 10., 1.) - 500. * PI;
    check(&half, &edges(&half, |_| true), round(1.), want, 16);
}

#[test]
fn balls_come_close_to_each_other() {
    for (size, r) in [([10., 20., 30.], 4.5), ([10., 30., 20.], 4.9)] {
        let m = cuboid([0.; 3], size).unwrap();
        let [a, b, c] = size.map(|x: f64| 2f64.mul_add(-r, x));
        let want = rolled(a * b, 2. * (a + b), c + 2. * r, r) - size.iter().product::<f64>();
        check(&m, &edges(&m, |_| true), round(r), want, 20);
    }
    let sharp = [[0., 0.], [40., 0.], [-10., 20.]];
    let m = extrude_polygon(&sharp, 0., 12.).unwrap();
    check(&m, &edges(&m, |_| true), round(1.), -108.318_17, 21);
}

#[test]
fn a_size_takes_no_opening_and_no_other_finish() {
    let foot = cuboid([0.; 3], [20., 20., 10.]).unwrap();
    let step = joined(&foot, &cuboid([0., 10., 9.], [20., 20., 20.]).unwrap());
    let bore = at(&cylinder(0.3, 12.).unwrap(), [10., 9.5, -1.]);
    let bored = without(&step, &bore);
    let edge = edges(&bored, |p| near(p[2], 10.) && near(p[1], 10.));
    refuses(&bored, &edge, round(1.), "choose a smaller one");
    refuses(&bored, &edge, bevel(1.), "choose a smaller one");
    let bar = cuboid([0.; 3], [10., 30., 20.]).unwrap();
    let top = edges(&bar, |p| near(p[2], 20.));
    refuses(&bar, &top, round(5.1), "choose a smaller size");
    let long = edges(&bar, |p| {
        near(p[2], 20.) && (near(p[0], 0.) || near(p[0], 10.))
    });
    refuses(&bar, &long, bevel(6.), "choose a smaller size");
}
