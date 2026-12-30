//! Rounds and bevels beside free surfaces, and along edges that are neither straight nor arcs.
use brep_core::{
    Model, analysis, boolean, cuboid, cylinder,
    edge_finish::{Finish, FinishedEdges, finish_edges},
    prism, sphere, transform,
};
use nurbs_core::curve::Curve;
use std::f64::consts::PI;

fn line(a: [f64; 2], b: [f64; 2]) -> Curve {
    Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    }
}

fn cubic(p: &[[f64; 2]]) -> Curve {
    let spans = p.len() - 3;
    let mut knots = vec![0.; 4];
    knots.extend((1..spans).map(|i| i as f64 / spans as f64));
    knots.extend([1.; 4]);
    Curve {
        degree: 3,
        knots,
        control_points: p.iter().map(|x| x.to_vec()).collect(),
        weights: vec![1.; p.len()],
        periodic: false,
    }
}

fn volume(m: &Model) -> f64 {
    analysis::mass_properties(m, 1e-5, 5_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn edges(m: &Model, wanted: impl Fn([f64; 3]) -> bool) -> Vec<usize> {
    let on = |c: &nurbs_core::curve::Curve, s: f64| {
        let [a, b] = c.domain();
        let p = c.evaluate(a + (b - a) * s).unwrap().point;
        wanted([p[0], p[1], p[2]])
    };
    (m.edges.iter().enumerate())
        .filter(|(_, e)| !e.degenerate && [0.2, 0.5, 0.7].iter().all(|s| on(&e.curve, *s)))
        .map(|(i, _)| i)
        .collect()
}

fn finished(m: &Model, wanted: impl Fn([f64; 3]) -> bool, finish: Finish) -> FinishedEdges {
    let chosen = edges(m, wanted);
    assert!(!chosen.is_empty());
    let out = finish_edges(m, &chosen, finish)
        .unwrap_or_else(|e| panic!("{finish:?} of {chosen:?}: {} {}", e.code, e.message));
    out.model.validate().unwrap();
    assert_eq!(out.model.bodies.len(), 1);
    out
}

fn near(value: f64, wanted: f64, within: f64) {
    assert!(
        (value - wanted).abs() <= within,
        "{value} instead of {wanted}"
    );
}

/// A smooth closed outline of four free curves.
fn outline() -> Vec<Curve> {
    vec![
        cubic(&[[10., 0.], [10., 6.], [4., 9.], [0., 9.]]),
        cubic(&[[0., 9.], [-4., 9.], [-12., 5.], [-12., 0.]]),
        cubic(&[[-12., 0.], [-12., -6.], [-5., -8.], [0., -8.]]),
        cubic(&[[0., -8.], [6., -8.], [10., -5.], [10., 0.]]),
    ]
}

fn length(wire: &[Curve]) -> f64 {
    let at = |c: &Curve, i: u32| {
        let p = c.evaluate(f64::from(i) / 20_000.).unwrap().point;
        [p[0], p[1]]
    };
    (wire.iter())
        .flat_map(|c| (0..20_000).map(move |i| (at(c, i), at(c, i + 1))))
        .map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]))
        .sum()
}

const ROUND: f64 = 1. - PI / 4.;
/// Distance of the centroid of the space between a unit round and its corner.
const PLACE: f64 = (5. / 6. - PI / 4.) / ROUND;

#[test]
fn a_smooth_outline_takes_away_what_pappus_says() {
    let wire = outline();
    let around = length(&wire);
    let m = prism::extrude(&[wire], 0., 5.).unwrap();
    let before = volume(&m);
    let top = |p: [f64; 3]| p[2] > 4.999;
    let out = finished(&m, top, Finish::Round { radius_mm: 1. });
    assert_eq!((out.runs.len(), out.runs[0].closed), (1, true));
    near(
        volume(&out.model),
        before - ROUND * (around - 2. * PI * PLACE),
        1e-5,
    );
    let ends = |p: [f64; 3]| p[2] > 4.999 || p[2] < 0.001;
    let out = finished(&m, ends, Finish::Bevel { distance_mm: 0.8 });
    assert_eq!(out.runs.len(), 2);
    let gone = 0.32 * (around - 2. * PI * 0.8 / 3.);
    near(volume(&out.model), before - 2. * gone, 1e-5);
}

#[test]
fn a_foot_on_a_plate_is_filled() {
    let wire = outline();
    let around = length(&wire);
    let stem = prism::extrude(&[wire], 0., 5.).unwrap();
    let plate = cuboid([-20., -20., -3.], [20., 20., 0.]).unwrap();
    let m = boolean(&plate, &stem, "union").unwrap();
    let foot = |p: [f64; 3]| p[2].abs() < 1e-6 && p[0].abs() < 19. && p[1].abs() < 19.;
    let out = finished(&m, foot, Finish::Round { radius_mm: 1. });
    assert!(out.runs[0].inner);
    near(
        volume(&out.model),
        volume(&m) + ROUND * (around + 2. * PI * PLACE),
        1e-5,
    );
}

/// A plate with one wavy side.
fn wavy() -> Model {
    let side = cubic(&[
        [10., 0.],
        [10., 3.],
        [13., 6.],
        [8., 10.],
        [10., 14.],
        [10., 20.],
    ]);
    let wire = vec![
        line([0., 0.], [10., 0.]),
        side,
        line([10., 20.], [0., 20.]),
        line([0., 20.], [0., 0.]),
    ];
    prism::extrude(&[wire], 0., 5.).unwrap()
}

#[test]
fn an_open_wavy_edge_ends_squarely_at_both_ends() {
    let m = wavy();
    let top = |p: [f64; 3]| p[2] > 4.999 && p[1] > 0.01 && p[1] < 19.99 && p[0] > 7.;
    let out = finished(&m, top, Finish::Round { radius_mm: 1. });
    near(volume(&out.model), 1_007.480_516, 1e-5);
    let out = finished(&m, top, Finish::Bevel { distance_mm: 1. });
    near(volume(&out.model), 1_001.553_190, 1e-5);
}

#[test]
fn free_and_straight_edges_meet_in_corners() {
    let m = wavy();
    let before = volume(&m);
    for finish in [
        Finish::Round { radius_mm: 1. },
        Finish::Bevel { distance_mm: 1. },
    ] {
        let top = finished(&m, |p| p[2] > 4.999, finish);
        assert!(volume(&top.model) < before - 10.);
        // The wavy side has smooth seams, which are no edges to finish.
        let seam = |p: [f64; 3]| p[0] > 7. && p[1] > 1. && p[1] < 19. && p[2] > 0.1 && p[2] < 4.9;
        let all = finished(&m, |p| !seam(p), finish);
        assert!(volume(&all.model) < volume(&top.model) - 5.);
    }
}

#[test]
fn slanted_corners_beside_a_free_wall_are_finished() {
    // The knots of the fitted edges come close to each other here.
    let side = cubic(&[[9.48, 0.83], [8.9, 3.83], [12.4, 5.04], [11.86, 8.04]]);
    let wire = vec![
        line([0., 0.], [9.48, 0.83]),
        side,
        line([11.86, 8.04], [0.6, 11.09]),
        line([0.6, 11.09], [0., 0.]),
    ];
    let m = prism::extrude(&[wire], 0., 5.9).unwrap();
    for finish in [
        Finish::Round { radius_mm: 0.2 },
        Finish::Round { radius_mm: 0.9 },
        Finish::Bevel { distance_mm: 0.9 },
    ] {
        let out = finished(&m, |p| p[2] > 5.899, finish);
        assert!(volume(&out.model) < volume(&m));
    }
}

#[test]
fn a_hole_through_a_free_wall_gets_a_rim() {
    let m = wavy();
    let rod = transform::affine(
        &cylinder(1.2, 30.).unwrap(),
        [
            [0., 0., 1., 5.],
            [1., 0., 0., 8.1],
            [0., 1., 0., 2.5],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let m = boolean(&m, &rod, "difference").unwrap();
    let rim = |p: [f64; 3]| p[0] > 8. && ((p[1] - 8.1).hypot(p[2] - 2.5) - 1.2).abs() < 1e-4;
    for finish in [
        Finish::Round { radius_mm: 0.5 },
        Finish::Bevel { distance_mm: 0.5 },
    ] {
        let out = finished(&m, rim, finish);
        assert!(out.runs[0].closed);
        assert!(volume(&out.model) < volume(&m));
    }
}

fn scaled(m: &Model, by: [f64; 3]) -> Model {
    let row = |k: usize| std::array::from_fn(|i| if i == k { by[k] } else { 0. });
    transform::affine(m, [row(0), row(1), row(2), [0., 0., 0., 1.]]).unwrap()
}

/// Almost a ball is free, a ball is not: both must give the same.
#[test]
fn walls_bent_both_ways_agree_with_the_ball() {
    let slab = cuboid([-20., -20., -3.], [20., 20., 4.]).unwrap();
    let ball = sphere(10.).unwrap();
    let cut = |m: &Model| boolean(m, &slab, "intersection").unwrap();
    let exact = cut(&ball);
    let free = cut(&scaled(&ball, [1.000_001, 1., 1.]));
    let rim = |p: [f64; 3]| (p[2] - 4.).abs() < 1e-6;
    for finish in [
        Finish::Round { radius_mm: 1. },
        Finish::Bevel { distance_mm: 1. },
    ] {
        let gone = [&exact, &free].map(|m| volume(m) - volume(&finished(m, rim, finish).model));
        assert!(gone[0] > 1.);
        near(gone[1], gone[0], 1e-4);
    }
    let egg = cut(&scaled(&ball, [1.6, 1., 1.]));
    finished(&egg, rim, Finish::Round { radius_mm: 1. });
}

/// The rim beside the middle of a ball is no circle and has many pieces.
#[test]
fn a_hole_beside_the_middle_of_a_ball_gets_a_rim() {
    let rod = transform::affine(
        &cylinder(3., 40.).unwrap(),
        [
            [1., 0., 0., 1.],
            [0., 1., 0., 0.5],
            [0., 0., 1., -20.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let m = boolean(&sphere(10.).unwrap(), &rod, "difference").unwrap();
    let rim = |p: [f64; 3]| p[2] > 5. && ((p[0] - 1.).hypot(p[1] - 0.5) - 3.).abs() < 1e-4;
    let out = finished(&m, rim, Finish::Round { radius_mm: 0.8 });
    near(volume(&m) - volume(&out.model), 6.827_05, 1e-4);
}

fn bent(by: f64) -> Model {
    let side = cubic(&[
        [10., 0.],
        [10. + by, 20. / 3.],
        [10. - by, 40. / 3.],
        [10., 20.],
    ]);
    let wire = vec![
        line([0., 0.], [10., 0.]),
        side,
        line([10., 20.], [0., 20.]),
        line([0., 20.], [0., 0.]),
    ];
    prism::extrude(&[wire], 0., 5.).unwrap()
}

#[test]
fn the_radius_may_change_beside_a_free_wall() {
    let top = |p: [f64; 3]| p[2] > 4.999 && p[0] > 9.;
    for [from_mm, to_mm] in [[0.5, 1.5], [1.5, 0.5]] {
        let finish = Finish::Taper { from_mm, to_mm };
        // Almost straight: the space beside a cone.
        let out = finished(&bent(1e-3), top, finish);
        near(volume(&out.model), 1000. - ROUND * 20. * 3.25 / 3., 1e-4);
        let out = finished(&bent(1.), top, finish);
        near(volume(&out.model), 1000. - ROUND * 20. * 3.25 / 3., 0.05);
    }
}

/// Smooth neighbours keep the radius of the joint.
#[test]
fn a_changing_radius_goes_on_evenly_past_its_edge() {
    let wire = vec![
        line([0., 0.], [10., 0.]),
        line([10., 0.], [10., 6.]),
        cubic(&[[10., 6.], [10., 10.], [14., 10.], [14., 14.]]),
        line([14., 14.], [14., 20.]),
        line([14., 20.], [0., 20.]),
        line([0., 20.], [0., 0.]),
    ];
    let m = prism::extrude(&[wire], 0., 5.).unwrap();
    let middle = |p: [f64; 3]| p[2] > 4.999 && p[1] > 6.01 && p[1] < 13.99 && p[0] > 9.9;
    let finish = Finish::Taper {
        from_mm: 0.5,
        to_mm: 1.5,
    };
    let out = finished(&m, middle, finish);
    // The straight neighbours leave an even section at the ends of the body.
    let lowest = |y: f64| {
        (out.model.vertices.iter())
            .filter(|v| (v.point[1] - y).abs() < 1e-6 && v.point[0] > 9.)
            .map(|v| v.point[2])
            .filter(|z| *z > 1.)
            .fold(5., f64::min)
    };
    let mut radii = [5. - lowest(0.), 5. - lowest(20.)];
    radii.sort_by(f64::total_cmp);
    near(radii[0], 0.5, 1e-5);
    near(radii[1], 1.5, 1e-5);
}

#[test]
fn what_does_not_fit_is_refused_with_the_edge() {
    let m = wavy();
    let top = edges(&m, |p| {
        p[2] > 4.999 && p[0] > 7. && p[1] > 0.01 && p[1] < 19.99
    });
    for finish in [
        Finish::Round { radius_mm: 6. },
        Finish::Bevel { distance_mm: 6. },
    ] {
        let e = finish_edges(&m, &top, finish).unwrap_err();
        assert_eq!(e.code, "BREP_EDGE_FINISH_REFUSED", "{}", e.message);
    }
}
