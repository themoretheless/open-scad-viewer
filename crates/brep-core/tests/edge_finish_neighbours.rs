//! New faces of edges beside free surfaces against the rest of the body, and faces beside an
//! edge that are narrower than the new one.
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

/// A smooth outline of four free curves.
fn oval() -> Vec<Curve> {
    vec![
        curve(&[[5., 0.], [5., 2.], [3., 4.], [0., 4.]]),
        curve(&[[0., 4.], [-3., 4.], [-6., 3.], [-6., 0.]]),
        curve(&[[-6., 0.], [-6., -2.], [-3., -5.], [0., -5.]]),
        curve(&[[0., -5.], [2., -5.], [5., -3.], [5., 0.]]),
    ]
}

fn moved(m: &Model, d: Point) -> Model {
    let place = [
        [1., 0., 0., d[0]],
        [0., 1., 0., d[1]],
        [0., 0., 1., d[2]],
        [0., 0., 0., 1.],
    ];
    transform::affine(m, place).unwrap()
}

fn volume(m: &Model) -> f64 {
    analysis::mass_properties(m, 1e-5, 5_000_000)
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
        .filter(|(_, e)| !e.degenerate && [0.2, 0.5, 0.7].iter().all(|s| on(&e.curve, *s)))
        .map(|(i, _)| i)
        .collect()
}

/// What an edge finish adds to the volume.
fn change(m: &Model, wanted: impl Fn(Point) -> bool, finish: Finish) -> f64 {
    let chosen = edges(m, wanted);
    let out = finish_edges(m, &chosen, finish)
        .unwrap_or_else(|e| panic!("{finish:?} of {chosen:?}: {} {}", e.code, e.message));
    out.model.validate().unwrap();
    volume(&out.model) - volume(m)
}

fn refusal(m: &Model, wanted: impl Fn(Point) -> bool, finish: Finish) -> String {
    let e = finish_edges(m, &edges(m, wanted), finish).unwrap_err();
    assert_eq!(e.code, "BREP_EDGE_FINISH_REFUSED", "{}", e.message);
    e.message
}

fn near(value: f64, wanted: f64, within: f64) {
    assert!(
        (value - wanted).abs() <= within,
        "{value} instead of {wanted}"
    );
}

#[test]
fn a_blind_hole_under_the_new_face_is_seen() {
    let body = prism::extrude(&[oval()], 0., 8.).unwrap();
    let pin = moved(&cylinder(0.3, 8.7).unwrap(), [4.4, 0., -1.]);
    let holed = boolean(&body, &pin, "difference").unwrap();
    let top = |p: Point| p[2] > 7.999;
    for finish in [round(1.5), bevel(1.5)] {
        change(&body, top, finish);
        let message = refusal(&holed, top, finish);
        assert!(message.contains("in the way"), "{message}");
    }
    // A small one stays above the hole and beside it.
    near(
        change(&holed, top, round(0.2)),
        change(&body, top, round(0.2)),
        1e-6,
    );
}

#[test]
fn a_pit_or_a_post_beside_the_edge_is_not_swallowed() {
    let block = cuboid([-20., -20., 0.], [20., 20., 5.]).unwrap();
    let tool = prism::extrude(&[oval()], -1., 6.).unwrap();
    let window = boolean(&block, &tool, "difference").unwrap();
    let pin = |z: f64, h: f64| moved(&cylinder(0.2, h).unwrap(), [6., 0.2, z]);
    let pit = boolean(&window, &pin(4.5, 10.), "difference").unwrap();
    let rim = |p: Point| {
        (p[2] - 5.).abs() < 1e-6
            && p[0].abs() < 19.
            && p[1].abs() < 19.
            && (p[0] - 6.).hypot(p[1] - 0.2) > 0.3
    };
    let plate = boolean(
        &cuboid([-20., -20., -3.], [20., 20., 0.]).unwrap(),
        &prism::extrude(&[oval()], 0., 5.).unwrap(),
        "union",
    )
    .unwrap();
    let post = boolean(&plate, &pin(-1., 2.), "union").unwrap();
    let foot = |p: Point| p[2].abs() < 1e-6 && rim([p[0], p[1], 5.]);
    for finish in [round(2.), bevel(2.)] {
        assert!(refusal(&pit, rim, finish).contains("in the way"));
        assert!(refusal(&post, foot, finish).contains("in the way"));
    }
    near(
        change(&pit, rim, round(0.5)),
        change(&window, rim, round(0.5)),
        1e-6,
    );
}

#[test]
fn a_rod_inside_the_fill_is_seen() {
    let plate = cuboid([-20., -20., -3.], [20., 20., 0.]).unwrap();
    let stem = prism::extrude(&[oval()], 0., 5.).unwrap();
    let mut m = boolean(&plate, &stem, "union").unwrap();
    for y in [-15., 14.] {
        let post = cuboid([4., y, -1.], [8., y + 1., 3.]).unwrap();
        m = boolean(&m, &post, "union").unwrap();
    }
    let place = [
        [1., 0., 0., 5.6],
        [0., 0., 1., -14.7],
        [0., 1., 0., 0.6],
        [0., 0., 0., 1.],
    ];
    let rod = transform::affine(&cylinder(0.15, 29.5).unwrap(), place).unwrap();
    let m = boolean(&m, &rod, "union").unwrap();
    let foot = |p: Point| p[2].abs() < 1e-6 && p[0].abs() < 7. && p[1].abs() < 7.;
    for finish in [round(2.), bevel(2.)] {
        assert!(refusal(&m, foot, finish).contains("in the way"));
    }
}

#[test]
fn an_unknown_edge_is_refused() {
    let m = cuboid([0.; 3], [1.; 3]).unwrap();
    for finish in [round(0.1), bevel(0.1)] {
        let e = finish_edges(&m, &[99], finish).unwrap_err();
        assert_eq!(e.message, "Choose an edge of the body");
    }
}

/// A rod drilled by another one from side to side: the edges of its rim bend by a few
/// hundred thousandths of a degree at their joints.
#[test]
fn a_hole_through_a_rod_gets_its_rims() {
    let rod = cylinder(6., 20.).unwrap();
    let drill = |from: f64| {
        let place = [
            [0., 0., 1., from],
            [1., 0., 0., 0.],
            [0., 1., 0., 10.],
            [0., 0., 0., 1.],
        ];
        let tool = transform::affine(&cylinder(3., 30.).unwrap(), place).unwrap();
        boolean(&rod, &tool, "difference").unwrap()
    };
    let rim = |p: Point| {
        p[0] > 0.
            && (p[1].hypot(p[2] - 10.) - 3.).abs() < 1e-3
            && (p[0].hypot(p[1]) - 6.).abs() < 1e-3
    };
    let (through, half) = (drill(-15.), drill(-1.));
    for finish in [round(0.3), round(0.8), bevel(0.8)] {
        near(
            change(&through, rim, finish),
            change(&half, rim, finish),
            1e-4,
        );
    }
}

/// An outline with an inner corner at (5, 6); the edge that ends there bulges a little.
fn ell(bulge: f64) -> Model {
    let [y, z] = [6. + bulge, 6. - bulge];
    let wire = vec![
        curve(&[[0., 0.], [10., 0.]]),
        curve(&[[10., 0.], [10., 6.]]),
        curve(&[[10., 6.], [8., y], [7., z], [5., 6.]]),
        curve(&[[5., 6.], [5., 12.]]),
        curve(&[[5., 12.], [0., 12.]]),
        curve(&[[0., 12.], [0., 0.]]),
    ];
    prism::extrude(&[wire], 0., 5.).unwrap()
}

#[test]
fn an_edge_ends_at_an_inner_corner() {
    let side = |p: Point| p[2] > 4.999 && p[0] > 5.01 && p[0] < 9.9 && p[1] > 5.;
    let top = |p: Point| p[2] > 4.999;
    // Up to the wall across it, which goes on below the new face.
    near(
        change(&ell(1e-4), side, round(0.8)),
        -5. * ROUND * 0.64,
        1e-3,
    );
    near(change(&ell(1e-4), side, bevel(0.8)), -5. * 0.32, 1e-3);
    change(&ell(0.5), side, round(0.8));
    change(&ell(0.5), side, bevel(0.8));
    // Both edges of the corner would leave a step between their faces.
    let message = refusal(&ell(0.5), top, round(0.8));
    assert!(message.contains("inner corner"), "{message}");
}

#[test]
fn a_neck_narrower_than_the_new_face_is_refused() {
    // A drop that hangs on a block by a neck of one millimetre.
    let wire = vec![
        curve(&[[10., 4.5], [10., 0.]]),
        curve(&[[10., 0.], [20., 0.]]),
        curve(&[[20., 0.], [20., 10.]]),
        curve(&[[20., 10.], [10., 10.]]),
        curve(&[[10., 10.], [10., 5.5]]),
        curve(&[[10., 5.5], [1., 9.75], [-3.5, 7.375], [-3.5, 5.]]),
        curve(&[[-3.5, 5.], [-3.5, 2.625], [1., 0.25], [10., 4.5]]),
    ];
    let m = prism::extrude(&[wire], 0., 5.).unwrap();
    let drop = |p: Point| p[2] > 4.999 && p[0] < 9.99;
    assert_eq!(edges(&m, drop).len(), 2);
    for finish in [round(0.3), bevel(0.3)] {
        change(&m, drop, finish);
    }
    for finish in [round(0.8), bevel(0.8)] {
        println!("NECK {}", refusal(&m, drop, finish));
    }
}

/// The area that a round takes from a rib of some width.
fn narrow(width: f64, radius: f64) -> f64 {
    let n = 100_000;
    let step = width / f64::from(n);
    let depth = |x: f64| radius - (radius * radius - (radius - x) * (radius - x)).sqrt();
    (0..n)
        .map(|i| depth(step * (f64::from(i) + 0.5)) * step)
        .sum()
}

#[test]
fn a_size_may_run_past_a_narrow_face() {
    let rib = cuboid([0.; 3], [2., 20., 10.]).unwrap();
    let top = |p: Point| p[2] > 9.99 && p[0] < 0.01;
    near(change(&rib, top, round(3.)), -20. * narrow(2., 3.), 1e-4);
    near(change(&rib, top, bevel(3.)), -20. * (4.5 - 0.5), 1e-4);
    // The hole reaches over the line where the round ends.
    let block = cuboid([0.; 3], [10., 20., 10.]).unwrap();
    let pin = moved(&cylinder(1.5, 12.).unwrap(), [3., 10., -1.]);
    let holed = boolean(&block, &pin, "difference").unwrap();
    let n = 1000;
    let mut inside = 0.;
    for i in 0..n {
        let y = 1.5 * (2. * (f64::from(i) + 0.5) / f64::from(n) - 1.);
        let half = (2.25 - y * y).sqrt();
        let from = 3. - half;
        inside += (narrow_from(from, 3.)) * 3. / f64::from(n);
    }
    near(
        change(&holed, top, round(3.)),
        -20. * ROUND * 9. + inside,
        1e-3,
    );
    // The rim of a tube, as wide as one millimetre.
    let tube = boolean(
        &cylinder(5., 10.).unwrap(),
        &moved(&cylinder(4., 12.).unwrap(), [0., 0., -1.]),
        "difference",
    )
    .unwrap();
    let outer = |p: Point| p[2] > 9.99 && p[0].hypot(p[1]) > 4.9;
    let n = 100_000;
    let want: f64 = (0..n)
        .map(|i| {
            let x = (f64::from(i) + 0.5) / f64::from(n);
            let depth = 1.5 - (2.25 - (1.5 - x) * (1.5 - x)).sqrt();
            2. * PI * (5. - x) * depth / f64::from(n)
        })
        .sum();
    near(change(&tube, outer, round(1.5)), -want, 1e-4);
}

/// The area that a round takes beyond a distance from its edge.
fn narrow_from(from: f64, radius: f64) -> f64 {
    narrow(radius, radius) - narrow(from, radius)
}

#[test]
fn what_stands_behind_a_narrow_face_is_not_cut() {
    let rib = cuboid([0.; 3], [2., 20., 10.]).unwrap();
    let step = cuboid([2., 0., 0.], [6., 20., 14.]).unwrap();
    let m = boolean(&rib, &step, "union").unwrap();
    let side = |p: Point| (p[2] - 10.).abs() < 0.01 && p[0] < 0.01;
    refusal(&m, side, round(3.));
    refusal(&rib, |p| p[2] > 9.99 && p[0] < 0.01, round(12.));
    let block = cuboid([0.; 3], [10., 20., 10.]).unwrap();
    let slot = cuboid([1., -1., 4.], [2., 21., 11.]).unwrap();
    let m = boolean(&block, &slot, "difference").unwrap();
    // The face beyond a slot is cut by the same round.
    let want = -20. * (narrow(1., 3.) + narrow_from(2., 3.));
    near(
        change(&m, |p| p[2] > 9.99 && p[0] < 0.01, round(3.)),
        want,
        1e-4,
    );
}
