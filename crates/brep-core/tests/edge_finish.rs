//! Edges of any body beside planes and figures around one axis are rounded and beveled.
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::{analysis::mass_properties, prism, transform::affine, *};
use nurbs_core::curve::Curve;
use std::f64::consts::PI;

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}
fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

const ROUND: Finish = Finish::Round { radius_mm: 1. };
const BEVEL: Finish = Finish::Bevel { distance_mm: 1. };

/// Area between two walls at a right angle and what replaces their corner, and the
/// distance of its middle from both walls, for a size of one.
fn corner(finish: Finish) -> [f64; 2] {
    match finish {
        Finish::Round { .. } => [1. - PI / 4., (5. / 6. - PI / 4.) / (1. - PI / 4.)],
        _ => [0.5, 1. / 3.],
    }
}

fn volume(m: &Model) -> f64 {
    let found = mass_properties(m, 1e-9, 2_000_000).unwrap();
    found.signed_volume_mm3
}

fn at(m: &Model, by: [f64; 3]) -> Model {
    let row = |i: usize| {
        std::array::from_fn(|k| {
            if k == 3 {
                by[i]
            } else {
                f64::from(u8::from(i == k))
            }
        })
    };
    affine(m, [row(0), row(1), row(2), [0., 0., 0., 1.]]).unwrap()
}

/// A tilted place, away from the axes.
fn tilted(m: &Model) -> Model {
    let (s, c) = 0.4f64.sin_cos();
    let (t, d) = 0.9f64.sin_cos();
    let rows = [
        [c, -s * d, s * t, 7.],
        [s, c * d, -c * t, -3.],
        [0., t, d, 2.],
        [0., 0., 0., 1.],
    ];
    affine(m, rows).unwrap()
}

/// Edges whose middle lies at a point.
fn edges(m: &Model, holds: impl Fn([f64; 3]) -> bool) -> Vec<usize> {
    (0..m.edges.len())
        .filter(|&e| {
            let c = &m.edges[e].curve;
            let [a, b] = c.domain();
            let p = c.evaluate(a.midpoint(b)).unwrap().point;
            holds([p[0], p[1], p[2]])
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Finish and compare the volume and the number of new faces.
fn check(
    m: &Model,
    chosen: &[usize],
    finish: Finish,
    change: f64,
    faces: usize,
    runs: usize,
) -> Model {
    let out = finish_edges(m, chosen, finish).unwrap();
    out.model.validate().unwrap();
    let (was, now) = (volume(m), volume(&out.model));
    assert!(
        (now - was - change).abs() < 2e-7 * was,
        "{now} {was} {change}"
    );
    assert_eq!(out.model.faces.len(), m.faces.len() + faces);
    assert_eq!(out.runs.len(), runs);
    out.model
}

fn refuses(m: &Model, chosen: &[usize], finish: Finish) -> String {
    let e = finish_edges(m, chosen, finish).unwrap_err();
    assert_eq!(e.code, "BREP_EDGE_FINISH_REFUSED", "{e:?}");
    e.message.clone()
}

fn plate() -> Model {
    cuboid([-20., -20., -5.], [20., 20., 5.]).unwrap()
}

fn drilled() -> Model {
    boolean(
        &plate(),
        &at(&cylinder(5., 20.).unwrap(), [0., 0., -10.]),
        "difference",
    )
    .unwrap()
}

fn on_circle(r: f64, z: f64) -> impl Fn([f64; 3]) -> bool {
    move |p| near(p[0].hypot(p[1]), r) && near(p[2], z)
}

#[test]
fn one_edge_of_a_rim_finishes_the_whole_rim() {
    for finish in [ROUND, BEVEL] {
        let [area, far] = corner(finish);
        let hole = drilled();
        let rim = edges(&hole, on_circle(5., 5.));
        assert_eq!(rim.len(), 4);
        let cut = -area * 2. * PI * (5. + far);
        let out = finish_edges(&hole, &rim[..1], finish).unwrap();
        assert!(out.runs[0].closed && !out.runs[0].inner);
        assert_eq!(out.runs[0].edges.len(), 4);
        check(&hole, &rim[..1], finish, cut, 4, 1);
        check(&tilted(&hole), &rim[2..], finish, cut, 4, 1);
        // Both rims at once.
        let both = [rim[0], edges(&hole, on_circle(5., -5.))[1]];
        check(&hole, &both, finish, 2. * cut, 8, 2);
    }
}

#[test]
fn a_boss_is_finished_at_its_foot_and_at_its_end() {
    let boss = boolean(
        &plate(),
        &at(&cylinder(5., 10.).unwrap(), [0., 0., 5.]),
        "union",
    )
    .unwrap();
    for finish in [ROUND, BEVEL] {
        let [area, far] = corner(finish);
        let (foot, end) = (
            edges(&boss, on_circle(5., 5.))[0],
            edges(&boss, on_circle(5., 15.))[0],
        );
        let fill = area * 2. * PI * (5. + far);
        let cut = -area * 2. * PI * (5. - far);
        check(&boss, &[foot], finish, fill, 4, 1);
        check(&boss, &[end], finish, cut, 4, 1);
        let out = check(&tilted(&boss), &[foot, end], finish, fill + cut, 8, 2);
        assert!(out.faces.len() > boss.faces.len());
    }
}

#[test]
fn straight_edges_end_at_faces_of_any_slope() {
    for finish in [ROUND, BEVEL] {
        let [area, _] = corner(finish);
        let hole = drilled();
        let side = edges(&hole, |p| near(p[0], 20.) && near(p[2], 5.));
        check(&hole, &side, finish, -40. * area, 1, 1);
        check(&tilted(&hole), &side, finish, -40. * area, 1, 1);
        // One end leans outwards, the other one inwards.
        let shear = [
            [1., 0.5, 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ];
        let lean = affine(&hole, shear).unwrap();
        let long = edges(&lean, |p| near(p[1], 20.) && near(p[2], 5.));
        check(&lean, &long, finish, -40. * area, 1, 1);
    }
}

#[test]
fn an_edge_between_two_walls_stops_at_them() {
    // A channel with a floor: its inner edges end at the open sides, the steps at walls.
    let block = cuboid([0., 0., 0.], [30., 20., 10.]).unwrap();
    let pocket = boolean(
        &block,
        &cuboid([5., 5., 4.], [25., 15., 12.]).unwrap(),
        "difference",
    )
    .unwrap();
    for finish in [ROUND, BEVEL] {
        let [area, _] = corner(finish);
        let floor = edges(&pocket, |p| near(p[1], 5.) && near(p[2], 4.));
        check(&pocket, &floor, finish, 20. * area, 1, 1);
        // The upright inner edge runs from the floor to the open top.
        let upright = edges(&pocket, |p| near(p[0], 5.) && near(p[1], 5.));
        check(&pocket, &upright, finish, 6. * area, 1, 1);
        // The rim of the pocket ends at the other rims.
        let rim = edges(&pocket, |p| near(p[1], 5.) && near(p[2], 10.));
        assert_eq!(rim.len(), 1);
        let step = boolean(
            &block,
            &cuboid([10., -1., 6.], [20., 21., 12.]).unwrap(),
            "difference",
        )
        .unwrap();
        // It ends at the walls of the step, which stay whole.
        let low = edges(&step, |p| near(p[1], 0.) && near(p[2], 6.));
        check(&step, &low, finish, -10. * area, 1, 1);
    }
}

#[test]
fn a_smooth_outline_is_finished_as_a_whole() {
    let line = |a: [f64; 2], b: [f64; 2]| Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    };
    let arc = |a: [f64; 2], c: [f64; 2], b: [f64; 2]| Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![a.to_vec(), c.to_vec(), b.to_vec()],
        weights: vec![1., 0.5f64.sqrt(), 1.],
        periodic: false,
    };
    let slot = |r: f64, z: [f64; 2]| {
        let wire = vec![
            line([-10., -r], [10., -r]),
            arc([10., -r], [10. + r, -r], [10. + r, 0.]),
            arc([10. + r, 0.], [10. + r, r], [10., r]),
            line([10., r], [-10., r]),
            arc([-10., r], [-10. - r, r], [-10. - r, 0.]),
            arc([-10. - r, 0.], [-10. - r, -r], [-10., -r]),
        ];
        prism::extrude(&[wire], z[0], z[1]).unwrap()
    };
    let key = slot(6., [0., 8.]);
    let holed = boolean(&plate(), &slot(6., [-9., 9.]), "difference").unwrap();
    for finish in [ROUND, BEVEL] {
        let [area, far] = corner(finish);
        let top = edges(&key, |p| near(p[1], -6.) && near(p[2], 8.));
        check(
            &key,
            &top,
            finish,
            -area * (40. + 2. * PI * (6. - far)),
            6,
            4,
        );
        let rim = edges(&holed, |p| near(p[1], 6.) && near(p[2], 5.));
        check(
            &holed,
            &rim,
            finish,
            -area * (40. + 2. * PI * (6. + far)),
            6,
            4,
        );
    }
}

#[test]
fn a_ball_rounds_a_corner_of_three_edges() {
    // All edges of a box, and three at a corner of a leaning block.
    let block = cuboid([0.; 3], [20., 14., 12.]).unwrap();
    let all: Vec<_> = (0..12).collect();
    let r = 2.;
    let out = finish_edges(&block, &all, Finish::Round { radius_mm: r })
        .unwrap()
        .model;
    out.validate().unwrap();
    assert_eq!(out.faces.len(), 6 + 12 + 8);
    let [a, b, c] = [16., 10., 8.];
    let want = a * b * c
        + 2. * r * (a * b + b * c + c * a)
        + PI * r * r * (a + b + c)
        + 4. / 3. * PI * r.powi(3);
    assert!(
        (volume(&out) - want).abs() < 1e-5,
        "{} {want}",
        volume(&out)
    );
    // The same corner turned inside out: a box taken from a larger one.
    let shell = boolean(
        &cuboid([-2.; 3], [20., 14., 12.]).unwrap(),
        &cuboid([0.; 3], [30.; 3]).unwrap(),
        "difference",
    )
    .unwrap();
    let three = edges(&shell, |p| {
        let zeros = p.iter().filter(|x| near(**x, 0.)).count();
        zeros >= 2 && p.iter().all(|x| *x > -1e-9)
    });
    assert_eq!(three.len(), 3);
    let out = finish_edges(&shell, &three, ROUND).unwrap().model;
    out.validate().unwrap();
    assert_eq!(out.faces.len(), shell.faces.len() + 4);
    let added = (1. - PI / 4.) * (19. + 13. + 11.) + 1. - PI / 6.;
    assert!((volume(&out) - volume(&shell) - added).abs() < 1e-5);
    // Leaning walls: the ball touches all three planes.
    let lean = affine(
        &block,
        [
            [1., 0.2, 0.3, 0.],
            [0., 1., -0.25, 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let corner = lean
        .vertices
        .iter()
        .position(|v| norm(v.point) < 1e-9)
        .unwrap();
    let three: Vec<_> = (0..12)
        .filter(|&e| lean.edges[e].vertices.contains(&corner))
        .collect();
    let out = finish_edges(&lean, &three, ROUND).unwrap().model;
    out.validate().unwrap();
    let center = {
        let n = [
            cross([1., 0., 0.], [0.2, 1., 0.]),
            cross([0.2, 1., 0.], [0.3, -0.25, 1.]),
            cross([0.3, -0.25, 1.], [1., 0., 0.]),
        ]
        .map(|n| n.map(|x| x / norm(n)));
        // At one from the three planes, inside.
        let det = dot(n[0], cross(n[1], n[2]));
        let sum: [f64; 3] = std::array::from_fn(|i| {
            (cross(n[1], n[2])[i] + cross(n[2], n[0])[i] + cross(n[0], n[1])[i]) / det
        });
        sum
    };
    let least = (out.vertices.iter())
        .map(|v| norm(std::array::from_fn(|i| v.point[i] - center[i])))
        .fold(f64::INFINITY, f64::min);
    assert!((least - 1.).abs() < 1e-6, "{least}");
}

#[test]
fn three_bevels_of_a_corner_cut_each_other() {
    let block = cuboid([0., 0., 0.], [10., 12., 14.]).unwrap();
    let three = edges(&block, |p| {
        let far = [near(p[0], 10.), near(p[1], 12.), near(p[2], 14.)];
        far.iter().filter(|x| **x).count() == 2
    });
    assert_eq!(three.len(), 3);
    let out = finish_edges(&block, &three, BEVEL).unwrap();
    // Two bevels share a pyramid of a third, all three one of a quarter.
    let shared = 3. / 3. - 0.25;
    let want = 1680. - 0.5 * 36. + shared;
    assert!(
        (volume(&out.model) - want).abs() < 1e-6,
        "{} {want}",
        volume(&out.model)
    );
    let out = finish_edges(&block, &three, ROUND).unwrap();
    assert_eq!(out.model.faces.len(), 10);
}

#[test]
fn walls_may_lean_and_bend() {
    // The end of a cone, and a ball cut flat.
    let cone = frustum(8., 3., 10.).unwrap();
    let ball = boolean(
        &sphere(8.).unwrap(),
        &cuboid([-9., -9., 3.], [9., 9., 9.]).unwrap(),
        "difference",
    )
    .unwrap();
    for finish in [ROUND, BEVEL] {
        for (body, r, z) in [(&cone, 3., 10.), (&cone, 8., 0.), (&ball, 55f64.sqrt(), 3.)] {
            let rim = edges(body, on_circle(r, z));
            assert_eq!(rim.len(), 4);
            let out = finish_edges(body, &rim[..1], finish).unwrap();
            out.model.validate().unwrap();
            assert!(volume(&out.model) < volume(body));
            assert_eq!(out.model.faces.len(), body.faces.len() + 4);
        }
    }
}

#[test]
fn a_size_that_does_not_fit_is_refused() {
    let hole = drilled();
    let rim = edges(&hole, on_circle(5., 5.));
    let side = edges(&hole, |p| near(p[0], 20.) && near(p[2], 5.));
    let round = |r: f64| Finish::Round { radius_mm: r };
    // Larger than the plate is thick: the round ends at its lower face.
    // The last one also leaves the plate over the middle of its sides.
    for (chosen, radius, taken) in [
        (&rim, 11., 1216.17186),
        (&side, 12., 1231.64343),
        (&rim, 16., 2882.05696),
    ] {
        let out = finish_edges(&hole, chosen, round(radius)).unwrap().model;
        out.validate().unwrap();
        assert!((volume(&hole) - volume(&out) - taken).abs() < 1e-3);
    }
    // Past the corners of the plate and its lower face.
    assert!(refuses(&hole, &rim, round(30.)).contains("smaller"));
    let thin = finish_edges(&hole, &rim, round(9.)).unwrap();
    thin.model.validate().unwrap();
    assert!(refuses(&hole, &[], ROUND).contains("at least one"));
    assert!(refuses(&hole, &[999], ROUND).contains("edge of the body"));
    // The seam between two quarters of the hole is no edge.
    let seam = edges(&hole, |p| near(p[0].hypot(p[1]), 5.) && near(p[2], 0.));
    assert!(refuses(&hole, &seam[..1], ROUND).contains("smooth"));
    // The rim of a cross hole bends both ways.
    let rod = cylinder(8., 30.).unwrap();
    let turned = affine(
        &cylinder(3., 40.).unwrap(),
        [
            [0., 0., 1., -20.],
            [1., 0., 0., 0.],
            [0., 1., 0., 15.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let cross = boolean(&rod, &turned, "difference").unwrap();
    let rim = edges(&cross, |p| {
        near(p[0].hypot(p[1]), 8.) && (p[2] - 15.).abs() < 3.5 && p[1].abs() < 3.1 && p[0] > 0.
    });
    assert!(!rim.is_empty());
    let out = finish_edges(&cross, &rim[..1], ROUND).unwrap().model;
    out.validate().unwrap();
    assert!(volume(&out) < volume(&cross) - 0.1);
    let wide = round(9.);
    assert!(refuses(&cross, &rim[..1], wide).contains("smaller"));
}

#[test]
fn faces_that_meet_name_all_their_edges() {
    let m = cuboid([0.; 3], [20., 20., 28.]).unwrap();
    let upright: Vec<usize> = (0..m.edges.len())
        .filter(|e| {
            let [a, b] = m.edges[*e].vertices.map(|v| m.vertices[v].point);
            a[2] != b[2]
        })
        .collect();
    let error = finish_edges(&m, &upright, Finish::Round { radius_mm: 15. }).unwrap_err();
    assert!(error.message.contains("choose a smaller size"), "{error:?}");
    let mut named = brep_core::refusal::take_edges(&error).unwrap_or_default();
    named.sort_unstable();
    assert_eq!(named, upright);
}
