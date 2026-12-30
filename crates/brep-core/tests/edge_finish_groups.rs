//! Several edges at once, what stands on the strips that go away, and edges as Booleans
//! leave them.
use brep_core::{
    Model, analysis, boolean, cuboid, cylinder,
    edge_finish::{Finish, finish_edges},
    prism, transform,
};
use nurbs_core::curve::Curve;
use std::f64::consts::PI;

type Point = [f64; 3];

const ROUND: f64 = 1. - PI / 4.;

fn round(radius_mm: f64) -> Finish {
    Finish::Round { radius_mm }
}

fn bevel(distance_mm: f64) -> Finish {
    Finish::Bevel { distance_mm }
}

fn curve(points: &[[f64; 2]]) -> Curve {
    let degree = points.len() - 1;
    let mut knots = vec![0.; degree + 1];
    knots.extend(vec![1.; degree + 1]);
    Curve {
        degree,
        knots,
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; points.len()],
        periodic: false,
    }
}

fn polygon(points: &[[f64; 2]]) -> Vec<Curve> {
    (0..points.len())
        .map(|i| curve(&[points[i], points[(i + 1) % points.len()]]))
        .collect()
}

fn block(low: Point, high: Point) -> Model {
    cuboid(low, high).unwrap()
}

fn joined(a: &Model, b: &Model) -> Model {
    boolean(a, b, "union").unwrap()
}

fn without(a: &Model, b: &Model) -> Model {
    boolean(a, b, "difference").unwrap()
}

/// A rod of a radius along x through a point.
fn rod_along_x(radius: f64, length: f64, from: Point) -> Model {
    let place = [
        [0., 0., 1., from[0]],
        [1., 0., 0., from[1]],
        [0., 1., 0., from[2]],
        [0., 0., 0., 1.],
    ];
    transform::affine(&cylinder(radius, length).unwrap(), place).unwrap()
}

fn volume(m: &Model) -> f64 {
    analysis::mass_properties(m, 1e-6, 20_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn edges(m: &Model, wanted: impl Fn(Point) -> bool) -> Vec<usize> {
    let on = |c: &Curve, s: f64| {
        let [a, b] = c.domain();
        let p = c.evaluate(a + (b - a) * s).unwrap().point;
        wanted([p[0], p[1], p[2]])
    };
    (m.edges.iter().enumerate())
        .filter(|(_, e)| !e.degenerate && [0.1, 0.5, 0.8].iter().all(|s| on(&e.curve, *s)))
        .map(|(i, _)| i)
        .collect()
}

fn like(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// The finished body and what it has more than the given one.
fn finished(m: &Model, chosen: &[usize], finish: Finish) -> (Model, f64) {
    assert!(!chosen.is_empty());
    let out = finish_edges(m, chosen, finish).unwrap().model;
    out.validate().unwrap();
    let more = volume(&out) - volume(m);
    (out, more)
}

fn refusal(m: &Model, chosen: &[usize], finish: Finish) -> String {
    assert!(!chosen.is_empty());
    let e = finish_edges(m, chosen, finish).unwrap_err();
    assert_eq!(e.code, "BREP_EDGE_FINISH_REFUSED", "{e:?}");
    e.message.clone()
}

#[track_caller]
fn near(value: f64, wanted: f64, within: f64) {
    assert!((value - wanted).abs() < within, "{value} {wanted}");
}

/// The upper edge along y at x = 0 and a height of 10.
fn front(p: Point) -> bool {
    like(p[0], 0.) && like(p[2], 10.)
}

#[test]
fn what_stands_on_the_strip_is_not_undercut() {
    let base = block([0.; 3], [12., 20., 10.]);
    // Held only at its ends once the wall behind it is gone.
    let collar = joined(&base, &block([-1., -1., 8.], [13., 21., 9.]));
    let foot = |x: f64| block([x, 9., 10.], [x + 1., 11., 14.]);
    let handle = joined(&foot(1.), &foot(6.));
    let handle = joined(&handle, &block([1., 9., 13.], [7., 11., 14.]));
    let handle = joined(&base, &handle);
    for m in [&collar, &handle] {
        for finish in [round(3.), bevel(3.)] {
            assert!(refusal(m, &edges(m, front), finish).contains("smaller"));
        }
        // Below the collar and beside the foot there is room.
        near(
            finished(m, &edges(m, front), round(0.9)).1,
            -20. * ROUND * 0.81,
            1e-5,
        );
    }
}

#[test]
fn a_higher_block_from_the_middle_of_the_edge_on_is_seen() {
    let rib = block([0.; 3], [2., 20., 10.]);
    for [from, to] in [[10., 20.], [0., 10.], [5., 10.], [9., 20.]] {
        let m = joined(&rib, &block([2., from, 0.], [8., to, 14.]));
        for finish in [round(3.), bevel(3.)] {
            assert!(refusal(&m, &edges(&m, front), finish).contains("smaller"));
        }
    }
}

#[test]
fn a_boss_that_reaches_over_the_line_a_little_is_seen() {
    let plate = block([0., -200., 0.], [200., 200., 10.]);
    let (s, c) = 1.875f64.to_radians().sin_cos();
    for (gap, room) in [(4.99, false), (5.01, true)] {
        let place = [
            [c, -s, 0., 100. + gap],
            [s, c, 0., 0.],
            [0., 0., 1., 5.],
            [0., 0., 0., 1.],
        ];
        let boss = transform::affine(&cylinder(100., 10.).unwrap(), place).unwrap();
        // Its far side stays on the plate only in part.
        let m = joined(&plate, &boss);
        let chosen = edges(&m, front);
        if room {
            near(
                finished(&m, &chosen, round(5.)).1,
                -400. * ROUND * 25.,
                1e-3,
            );
        } else {
            assert!(refusal(&m, &chosen, round(5.)).contains("smaller"));
        }
    }
}

#[test]
fn no_tooth_stays_behind_a_shallow_notch() {
    let m = without(
        &block([0.; 3], [12., 20., 10.]),
        &block([-1., 8., 4.], [1., 12., 11.]),
    );
    let chosen = edges(&m, front);
    assert_eq!(chosen.len(), 2);
    for finish in [round(3.), bevel(3.)] {
        assert!(refusal(&m, &chosen, finish).contains("end of the edge"));
    }
    near(finished(&m, &chosen, bevel(0.9)).1, -16. * 0.405, 1e-6);
}

#[test]
fn a_size_a_little_over_a_width_gets_an_answer() {
    let m = block([0.; 3], [2., 20., 10.]);
    let chosen = edges(&m, front);
    for radius in [2.000003, 2.0001, 2.0005] {
        // The proofs for free surfaces took minutes here.
        match finish_edges(&m, &chosen, round(radius)) {
            Ok(done) => near(volume(&done.model) - 400., -17.17, 0.02),
            Err(e) => assert_eq!(e.code, "BREP_EDGE_FINISH_REFUSED", "{e:?}"),
        }
    }
}

#[test]
fn a_hole_across_the_lower_line_of_a_rib_is_no_obstacle() {
    let m = without(
        &block([0.; 3], [2., 20., 10.]),
        &rod_along_x(1., 6., [-2., 10., 7.]),
    );
    let chosen = edges(&m, front);
    near(finished(&m, &chosen, round(3.)).1, -37.43153, 1e-4);
    near(finished(&m, &chosen, bevel(3.)).1, -79.33333, 1e-4);
}

#[test]
fn equal_bodies_of_one_model_are_finished_together() {
    let blocks = joined(
        &block([0.; 3], [10., 10., 7.]),
        &block([30., 0., 0.], [40., 10., 7.]),
    );
    assert_eq!(blocks.bodies.len(), 2);
    let tops = edges(&blocks, |p| like(p[2], 7.));
    near(finished(&blocks, &tops, round(0.8)).1, -10.594_929, 1e-5);
    let posts = edges(&blocks, |p| p[2] > 0.1 && p[2] < 6.9);
    near(
        finished(&blocks, &posts, bevel(0.8)).1,
        -8. * 7. * 0.32,
        1e-6,
    );
}

/// An outline whose side at x = 0 is flat and whose other side may bulge.
fn rib(width: f64, bulge: f64) -> Model {
    let out = width + bulge;
    let wire = vec![
        curve(&[[0., 0.], [width, 0.]]),
        curve(&[[width, 0.], [out, 4.], [out, 8.], [width, 12.]]),
        curve(&[[width, 12.], [0., 12.]]),
        curve(&[[0., 12.], [0., 0.]]),
    ];
    prism::extrude(&[wire], 0., 7.).unwrap()
}

#[test]
fn new_faces_that_take_all_of_a_rib_are_refused() {
    for width in [1.1, 1.9] {
        let m = rib(width, 0.02);
        let long = edges(&m, |p| like(p[2], 7.) && p[1] > 1e-3 && p[1] < 11.999);
        assert_eq!(long.len(), 2);
        for finish in [round(1.), bevel(1.)] {
            refusal(&m, &long, finish);
        }
    }
    let m = rib(3., 0.02);
    let long = edges(&m, |p| like(p[2], 7.) && p[1] > 1e-3 && p[1] < 11.999);
    near(finished(&m, &long, bevel(1.)).1, -12., 2e-2);
}

const L: [[f64; 2]; 6] = [
    [0., 0.],
    [20., 0.],
    [20., 10.],
    [10., 10.],
    [10., 20.],
    [0., 20.],
];

/// Vertical edges first and then the others, against all of them at once.
#[test]
fn a_pocket_and_a_boss_with_an_inner_corner_at_once() {
    let base = block([-10., -10., 0.], [30., 30., 8.]);
    let free = {
        let mut wire = polygon(&[[0., 0.], [10., 0.], [10., 20.], [0., 20.]]);
        wire[1] = curve(&[[10., 0.], [10.6, 7.], [9.4, 13.], [10., 20.]]);
        wire
    };
    for (wire, finishes) in [
        (polygon(&L), vec![round(0.8), bevel(0.8)]),
        (free, vec![round(0.8)]),
    ] {
        let body = |a: f64, b: f64| prism::extrude(std::slice::from_ref(&wire), a, b).unwrap();
        let pocket = without(&base, &body(3., 9.));
        let boss = joined(&base, &body(4., 15.));
        for (m, low, high) in [(&pocket, 3., 8.), (&boss, 8., 15.)] {
            let own = |p: Point| p[0] > -5. && p[0] < 25. && p[1] > -5. && p[1] < 25.;
            let level = |p: Point| own(p) && (like(p[2], low) || like(p[2], high));
            let post = |p: Point| own(p) && p[2] > low + 0.1 && p[2] < high - 0.1;
            for &finish in &finishes {
                let all = [edges(m, level), edges(m, post)].concat();
                let once = finished(m, &all, finish).1;
                let (first, one) = finished(m, &edges(m, post), finish);
                let two = finished(&first, &edges(&first, level), finish).1;
                near(once, one + two, 1e-5);
            }
        }
    }
}

#[test]
fn an_edge_between_two_free_walls_joins_them() {
    let wire = vec![
        curve(&[[0., 0.], [10., 0.]]),
        curve(&[[10., 0.], [10.6, 7.], [9.4, 13.], [10., 20.]]),
        curve(&[[10., 20.], [0., 20.]]),
        curve(&[[0., 20.], [0.6, 13.], [-0.6, 7.], [0., 0.]]),
    ];
    let m = prism::extrude(&[wire], 0., 7.).unwrap();
    let top = |p: Point| like(p[2], 7.);
    let free = edges(&m, |p| top(p) && p[1] > 1e-3 && p[1] < 19.999);
    let three = edges(&m, |p| top(p) && p[1] < 19.999);
    let [two, all] = [&free, &three].map(|e| finished(&m, e, round(0.8)).1);
    // The end is 10 mm long; both corners, a little wider than square, are taken only once.
    // The bend of the walls is left out of this.
    let angle = PI / 2. + (0.6f64 / 7.).atan();
    let kite = 1. / (angle / 2.).tan() - 0.5 / angle.tan();
    let corner = kite * 0.8f64.powi(3) * (5. / 3. - PI / 2.);
    near(all - two, -10. * ROUND * 0.64 + 2. * corner, 3e-4);
}

/// The rim on a rod of a radius of 6 of a hole along x at a height of 20.
fn rim(m: &Model, off: f64, radius: f64) -> Vec<usize> {
    edges(m, |p| {
        p[0] > 0.
            && (p[0].hypot(p[1]) - 6.).abs() < 1e-3
            && ((p[1] - off).hypot(p[2] - 20.) - radius).abs() < 1e-3
    })
}

#[test]
fn rims_are_finished_wherever_the_seams_are() {
    let rod = cylinder(6., 40.).unwrap();
    let drill = |radius: f64, off: f64| rod_along_x(radius, 40., [-20., off, 20.]);
    let m = without(&rod, &drill(3., 0.));
    near(finished(&m, &rim(&m, 0., 3.), bevel(1.)).1, -10.0524, 1e-3);
    // Its edges bend by a fiftieth of a degree at one joint.
    let m = without(&rod, &drill(1., 4.5));
    near(
        finished(&m, &rim(&m, 4.5, 1.), bevel(0.3)).1,
        -0.327_167,
        2e-5,
    );
    // Cut in two and joined again: a wall has a double row where the rim passes it.
    let m = without(&rod, &rod_along_x(2., 20., [0., 0., 20.]));
    let part = |from: f64, to: f64| {
        let keep = block([-9., -9., from], [9., 9., to]);
        boolean(&m, &keep, "intersection").unwrap()
    };
    let m = joined(&part(-1., 20.7), &part(20.7, 41.));
    near(
        finished(&m, &rim(&m, 0., 2.)[..1], round(0.5)).1,
        -1.228_379,
        1e-4,
    );
}
