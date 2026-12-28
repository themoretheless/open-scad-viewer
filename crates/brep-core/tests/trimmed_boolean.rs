//! Cuts of solids with any faces, checked by the volumes of the parts.
use brep_core::analysis::mass_properties;
use brep_core::analytic_features::{EdgeFinish, finish_edge};
use brep_core::{Model, boolean, cuboid, cylinder, sphere, torus, tube};

/// The model turned about X by an angle and then moved.
fn placed(model: &Model, angle: f64, by: [f64; 3]) -> Model {
    let (s, c) = angle.sin_cos();
    let mut model = model.clone();
    let turn = |p: &mut [f64]| {
        let (y, z) = (p[1], p[2]);
        p[0] += by[0];
        p[1] = c * y - s * z + by[1];
        p[2] = s * y + c * z + by[2];
    };
    model.vertices.iter_mut().for_each(|v| turn(&mut v.point));
    for edge in &mut model.edges {
        edge.curve.control_points.iter_mut().for_each(|p| turn(p));
    }
    for face in &mut model.faces {
        (face.surface.control_points.iter_mut().flatten()).for_each(|p| turn(p));
    }
    model.validate().unwrap();
    model
}

fn volume(model: &Model) -> f64 {
    if model.faces.is_empty() {
        return 0.;
    }
    let found = mass_properties(model, 1e-6, 20_000_000).unwrap();
    found.signed_volume_mm3
}

/// The parts of two solids add up; returns difference and intersection.
fn parts(a: &Model, b: &Model) -> [Model; 2] {
    let of = |x: &Model, y: &Model, op: &str| {
        let out = boolean(x, y, op).unwrap_or_else(|e| panic!("{op}: {e:?}"));
        out.validate().unwrap();
        out
    };
    let [ab, ba, both, all] = [
        of(a, b, "difference"),
        of(b, a, "difference"),
        of(a, b, "intersection"),
        of(a, b, "union"),
    ];
    let [va, vb, vab, vba, vi, vu] = [a, b, &ab, &ba, &both, &all].map(volume);
    let near = 2e-6 * va.max(vb);
    assert!((vab + vi - va).abs() < near, "{vab} + {vi} is not {va}");
    assert!((vba + vi - vb).abs() < near, "{vba} + {vi} is not {vb}");
    assert!(
        (vu + vi - va - vb).abs() < near,
        "{vu} + {vi} is not {va} + {vb}"
    );
    assert!(vi > 0. && vab < va);
    [ab, both]
}

fn rounded_block() -> Model {
    let block = cuboid([0.; 3], [40., 30., 20.]).unwrap();
    let edge = (block.edges.iter())
        .position(|e| {
            let [p, q] = e.vertices.map(|v| block.vertices[v].point);
            (p[1] - q[1]).abs() < 1e-9
                && (p[2] - q[2]).abs() < 1e-9
                && p[1].max(q[1]) > 29.
                && p[2] > 19.
        })
        .unwrap();
    finish_edge(&block, edge, EdgeFinish::Round { radius_mm: 6. })
        .unwrap()
        .0
}

#[test]
fn a_slanted_drill_through_a_rounding() {
    let drill = placed(&cylinder(3., 80.).unwrap(), 0.7, [17., 40., -12.]);
    let [cut, core] = parts(&rounded_block(), &drill);
    assert_eq!(cut.bodies.len(), 1);
    // A second cut meets the first one.
    let second = placed(&cylinder(2., 60.).unwrap(), -0.4, [18.3, 5., -8.]);
    parts(&cut, &second);
    parts(&core, &placed(&sphere(5.).unwrap(), 0.3, [15., 22.3, 9.1]));
}

#[test]
fn pipes_that_cross_at_an_angle() {
    let pipe = tube(8., 5., 60.).unwrap();
    let branch = placed(&cylinder(3.3, 50.).unwrap(), 1.1, [0.7, 4., 21.]);
    parts(&pipe, &branch);
}

#[test]
fn round_bodies_with_one_closed_section() {
    let ball = sphere(10.).unwrap();
    let pin = placed(&cylinder(2.5, 30.).unwrap(), 0.35, [1.3, 0.4, 2.1]);
    parts(&ball, &pin);
    let ring = torus(12., 4.).unwrap();
    parts(&ring, &placed(&sphere(3.).unwrap(), 0.2, [12.3, 1.7, 2.9]));
}

#[test]
fn a_cut_that_leaves_two_bodies() {
    let slab = placed(
        &cuboid([-30., -30., 0.], [70., 60., 3.]).unwrap(),
        0.25,
        [0.4, 0., 6.],
    );
    let [halves, _] = parts(&rounded_block(), &slab);
    assert_eq!(halves.bodies.len(), 2);
}

#[test]
fn an_inner_cut_leaves_a_cavity() {
    let ball = placed(&sphere(4.).unwrap(), 0.4, [20., 15., 9.]);
    let cut = boolean(&rounded_block(), &ball, "difference").unwrap();
    assert_eq!((cut.bodies.len(), cut.shells.len()), (1, 2));
    // A cut beside the cavity keeps it, a cut into it opens it.
    let away = placed(&cylinder(2., 40.).unwrap(), 0.3, [6., 12., -8.]);
    let [side, _] = parts(&cut, &away);
    assert_eq!((side.bodies.len(), side.shells.len()), (1, 2));
    let into = placed(&cylinder(1.5, 40.).unwrap(), 0.3, [21., 12., 9.]);
    let [open, _] = parts(&cut, &into);
    assert_eq!((open.bodies.len(), open.shells.len()), (1, 1));
    // The cavity itself is cut away with everything around it.
    let core = placed(&cylinder(7., 60.).unwrap(), 0.1, [20.3, 16., -20.]);
    let [ring, plug] = parts(&cut, &core);
    assert_eq!((ring.shells.len(), plug.shells.len()), (1, 2));
}

#[test]
fn a_cut_through_several_bodies() {
    let slab = placed(
        &cuboid([-30., -30., 0.], [70., 60., 3.]).unwrap(),
        0.25,
        [0.4, 0., 6.],
    );
    let halves = boolean(&rounded_block(), &slab, "difference").unwrap();
    let drill = placed(&cylinder(3., 80.).unwrap(), 0.5, [17.2, 33., -12.]);
    let [cut, core] = parts(&halves, &drill);
    assert_eq!((cut.bodies.len(), core.bodies.len()), (2, 2));
}

/// Both solids turned together, so that no axis helps.
fn turned(a: &Model, b: &Model) -> [Model; 2] {
    [a, b].map(|m| placed(m, 0.37, [3., -2., 5.]))
}

fn moved(model: &Model, by: [f64; 3]) -> Model {
    placed(model, 0., by)
}

/// Union of solids that only touch, and their difference.
fn touching(a: &Model, b: &Model) -> Model {
    let all = boolean(a, b, "union").unwrap();
    let [va, vb, vu] = [a, b, &all].map(volume);
    assert!(
        (va + vb - vu).abs() < 2e-6 * va.max(vb),
        "{va} + {vb} is not {vu}"
    );
    assert_eq!(all.bodies.len(), 1);
    let same = boolean(a, b, "difference").unwrap();
    assert!((volume(&same) - va).abs() < 2e-6 * va);
    assert!(boolean(a, b, "intersection").unwrap().is_empty());
    all
}

#[test]
fn a_round_pocket_from_a_face() {
    let pin = moved(&cylinder(4., 8.).unwrap(), [15., 12., 12.]);
    let [a, b] = turned(&rounded_block(), &pin);
    let [cut, _] = parts(&a, &b);
    assert_eq!(cut.faces.len(), a.faces.len() + b.faces.len() - 1);
}

#[test]
fn a_slot_flush_with_two_faces() {
    // The slot opens at the top and at one side.
    let slot = cuboid([0., 5., 12.], [18., 12., 20.]).unwrap();
    let [a, b] = turned(&rounded_block(), &slot);
    parts(&a, &b);
    // A corner of the tool on a corner of the part.
    let corner = cuboid([0., 0., 13.], [9., 8., 20.]).unwrap();
    let [a, b] = turned(&rounded_block(), &corner);
    parts(&a, &b);
}

#[test]
fn a_boss_on_a_face() {
    let boss = moved(&cylinder(5., 9.).unwrap(), [20., 12., 20.]);
    let [a, b] = turned(&rounded_block(), &boss);
    let all = touching(&a, &b);
    assert_eq!(all.faces.len(), a.faces.len() + b.faces.len() - 1);
    // A block that hangs over the edge of the face.
    let over = cuboid([-5., 4., 20.], [15., 13., 26.]).unwrap();
    let [a, b] = turned(&rounded_block(), &over);
    touching(&a, &b);
}

#[test]
fn a_drill_that_ends_in_a_face() {
    let drill = moved(&cylinder(3., 20.).unwrap(), [15., 12., 0.]);
    let [a, b] = turned(&rounded_block(), &drill);
    let [cut, core] = parts(&a, &b);
    // The core goes back into its hole.
    let whole = touching(&cut, &core);
    assert!((volume(&whole) - volume(&a)).abs() < 1e-2);
    let count = |m: &Model| [m.faces.len(), m.edges.len(), m.vertices.len()];
    assert_eq!(count(&whole), count(&a), "no seam stays");
}

#[test]
fn two_blocks_side_by_side_have_no_seam() {
    let block = rounded_block();
    let next = cuboid([0., -10., 0.], [40., 0., 20.]).unwrap();
    let [a, b] = turned(&block, &next);
    let all = touching(&a, &b);
    // Four sides go on over the seam; the other end takes the place of the
    // touched one.
    assert_eq!(all.faces.len(), a.faces.len());
    assert_eq!(all.edges.len(), a.edges.len());
    assert_eq!(all.vertices.len(), a.vertices.len());
}

#[test]
fn an_edge_through_an_edge() {
    let tool = cuboid([10., 0., 0.], [18., 30., 30.]).unwrap();
    // The first edge of the tool lies on an edge of the block.
    let [a, b] = turned(&rounded_block(), &placed(&tool, -0.6, [0., 0., 20.]));
    parts(&a, &b);
    // Edges of the tool cross edges of the block at points.
    let wedge = placed(&tool, -0.6, [0., -2., 14.]);
    let [a, b] = turned(&rounded_block(), &wedge);
    parts(&a, &b);
    // With its first edge on a face it would leave an edge of four faces.
    let wedge = placed(&tool, -0.6, [0., 0., 14.]);
    let [a, b] = turned(&rounded_block(), &wedge);
    assert!(boolean(&a, &b, "difference").is_err());
}

/// The model turned about the vertical through a point.
fn spun(model: &Model, angle: f64, at: [f64; 2]) -> Model {
    let (s, c) = angle.sin_cos();
    let mut model = model.clone();
    let turn = |p: &mut [f64]| {
        let (x, y) = (p[0] - at[0], p[1] - at[1]);
        p[0] = c * x - s * y + at[0];
        p[1] = s * x + c * y + at[1];
    };
    model.vertices.iter_mut().for_each(|v| turn(&mut v.point));
    for edge in &mut model.edges {
        edge.curve.control_points.iter_mut().for_each(|p| turn(p));
    }
    for face in &mut model.faces {
        (face.surface.control_points.iter_mut().flatten()).for_each(|p| turn(p));
    }
    model
}

#[test]
fn a_pocket_grows_by_a_hair() {
    let at = [15., 12.];
    let pin =
        |radius: f64, deep: f64| moved(&cylinder(radius, 30.).unwrap(), [at[0], at[1], 20. - deep]);
    let block = boolean(&rounded_block(), &pin(4.999, 6.), "difference").unwrap();
    for i in 0..5 {
        // The seam of the old wall passes all places between two chords.
        let tool = spun(&pin(5., 8.), 0.05 + 0.03 * f64::from(i), at);
        let cut = boolean(&block, &tool, "difference").unwrap();
        let want = volume(&rounded_block()) - 200. * std::f64::consts::PI;
        assert!(
            (volume(&cut) - want).abs() < 1e-2,
            "{} is not {want}",
            volume(&cut)
        );
        assert_eq!(cut.faces.len(), rounded_block().faces.len() + 5);
    }
}

#[test]
fn a_bore_goes_on_from_the_other_side() {
    let block = rounded_block();
    let from = |low: f64, high: f64| moved(&cylinder(4., high - low).unwrap(), [15., 12., low]);
    let half = boolean(&block, &from(9., 30.), "difference").unwrap();
    let [cut, _] = parts(&half, &spun(&from(-15., 9.4), 0.3, [15., 12.]));
    let want = volume(&block) - 320. * std::f64::consts::PI;
    assert!((volume(&cut) - want).abs() < 1e-2);
}

/// A block whose top is a flat ring-shaped hill around a dimple that ends at
/// the height of 10 with a level tangent plane.
fn dimpled() -> Model {
    use brep_core::direct_edit::replace_face;
    const REACH: f64 = 1.2;
    let block = cuboid([-10., -10., 0.], [10., 10., 10.]).unwrap();
    let top = (block.faces.iter())
        .position(|f| {
            (f.surface.control_points.iter().flatten()).all(|p| (p[2] - 10.).abs() < 1e-9)
        })
        .unwrap();
    // Poles of the powers 0, 2 and 4 over [-REACH, REACH].
    let poles = |i: usize| {
        let ends: Vec<f64> = (0..4).map(|k| if k < i { REACH } else { -REACH }).collect();
        let mut square = 0.;
        for a in 0..4 {
            for b in a + 1..4 {
                square += ends[a] * ends[b] / 6.;
            }
        }
        [1., square, ends.iter().product::<f64>()]
    };
    let line = |i: usize| 10. * REACH * (i as f64 / 2. - 1.);
    let net = (0..5)
        .map(|i| {
            (0..5)
                .map(|j| {
                    let ([_, a, b], [_, c, d]) = (poles(i), poles(j));
                    let height = 0.5 * (a + c) - b - d - 2. * a * c;
                    vec![line(i), line(j), 10. + 2. * height]
                })
                .collect()
        })
        .collect();
    let knots: Vec<f64> = [[0.; 5], [1.; 5]].concat();
    let surface = nurbs_core::surface::Surface {
        degree_u: 4,
        degree_v: 4,
        knots_u: knots.clone(),
        knots_v: knots,
        control_points: net,
        weights: vec![vec![1.; 5]; 5],
        periodic_u: false,
        periodic_v: false,
    };
    let budget = nurbs_core::foundation::guards::Budget::new(20_000_000, 8, 120_000).unwrap();
    replace_face(&block, top, &surface, &budget).unwrap().model
}

#[test]
fn one_tangent_point_is_not_a_common_surface() {
    let part = dimpled();
    let lid = |z: f64| cuboid([-15., -15., z], [15., 15., 20.]).unwrap();
    // Two closed sections around the hill.
    parts(&part, &lid(10.02));
    // The lid touches the middle of the dimple and still cuts the hill.
    if let Ok(cut) = boolean(&part, &lid(10.), "difference") {
        assert!(volume(&cut) < volume(&part) - 1e-2);
    }
}

#[test]
fn an_edge_that_only_touches_changes_nothing() {
    // The wedge stands on its edge in the middle of the top.
    let wedge = placed(
        &cuboid([10., 0., 0.], [18., 6., 6.]).unwrap(),
        std::f64::consts::FRAC_PI_4,
        [0., 11., 20.],
    );
    let [a, b] = turned(&rounded_block(), &wedge);
    let same = boolean(&a, &b, "difference").unwrap();
    assert!((volume(&same) - volume(&a)).abs() < 1e-3);
    assert_eq!(same.faces.len(), a.faces.len());
    // Two bodies: along the edge they hold no material together.
    let both = boolean(&a, &b, "union").unwrap();
    assert_eq!(both.bodies.len(), 2);
    assert!((volume(&both) - volume(&a) - volume(&b)).abs() < 1e-3);
}

#[test]
fn a_ball_lies_free_in_a_cavity() {
    let ball = |r: f64| placed(&sphere(r).unwrap(), 0.4, [20., 15., 9.]);
    let hollow = boolean(&rounded_block(), &ball(6.), "difference").unwrap();
    let all = boolean(&hollow, &ball(2.), "union").unwrap();
    assert_eq!((all.bodies.len(), all.shells.len()), (2, 3));
    let want = volume(&hollow) + volume(&ball(2.));
    assert!((volume(&all) - want).abs() < 1e-3);
}

/// A block with a flat top at the height of 10 and a smooth hill off its
/// middle, as one surface.
fn hilly() -> Model {
    use brep_core::direct_edit::replace_face;
    let block = cuboid([-10., -10., 0.], [10., 10., 10.]).unwrap();
    let top = (block.faces.iter())
        .position(|f| {
            (f.surface.control_points.iter().flatten()).all(|p| (p[2] - 10.).abs() < 1e-9)
        })
        .unwrap();
    let mut knots = vec![0.; 3];
    knots.extend((1..8).map(|i| f64::from(i) / 8.));
    knots.extend([1.; 3]);
    let place = |i: usize| 24. * (knots[i + 1] + knots[i + 2]) / 2. - 12.;
    let net = (0..10)
        .map(|i| {
            let height = |j: usize| if (i, j) == (6, 6) { 12. } else { 10. };
            (0..10)
                .map(|j| vec![place(i), place(j), height(j)])
                .collect()
        })
        .collect();
    let surface = nurbs_core::surface::Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: knots.clone(),
        knots_v: knots.clone(),
        control_points: net,
        weights: vec![vec![1.; 10]; 10],
        periodic_u: false,
        periodic_v: false,
    };
    let budget = nurbs_core::foundation::guards::Budget::new(20_000_000, 8, 120_000).unwrap();
    replace_face(&block, top, &surface, &budget).unwrap().model
}

#[test]
fn a_common_part_does_not_hide_a_hill() {
    let part = hilly();
    let hill = volume(&part) - 4000.;
    assert!(hill > 1., "{hill}");
    for lid in [
        cuboid([-8., -8., 10.], [8., 8., 20.]).unwrap(),
        cuboid([-15., -15., 10.], [15., 15., 20.]).unwrap(),
    ] {
        // Level tangents at the foot of the hill: a refusal is an answer too.
        if let Ok(cut) = boolean(&part, &lid, "difference") {
            assert!((volume(&cut) - 4000.).abs() < 1e-2, "{}", volume(&cut));
        }
        if let Ok(both) = boolean(&part, &lid, "intersection") {
            assert!((volume(&both) - hill).abs() < 1e-2, "{}", volume(&both));
        }
    }
}

#[test]
fn overlapping_bodies_of_one_tool_are_refused() {
    let ball = |x: f64| placed(&sphere(2.).unwrap(), 0.4, [x, 12., 9.]);
    let mut pair = boolean(&ball(12.), &ball(24.), "union").unwrap();
    let nearer = |p: &mut [f64]| {
        if p[0] > 18. {
            p[0] -= 9.;
        }
    };
    pair.vertices.iter_mut().for_each(|v| nearer(&mut v.point));
    for edge in &mut pair.edges {
        edge.curve.control_points.iter_mut().for_each(|p| nearer(p));
    }
    for face in &mut pair.faces {
        (face.surface.control_points.iter_mut().flatten()).for_each(|p| nearer(p));
    }
    for operation in ["difference", "intersection", "union"] {
        assert!(boolean(&rounded_block(), &pair, operation).is_err());
    }
}

#[test]
fn a_cut_level_with_a_ridge() {
    let crest = 20. + 3. * 2f64.sqrt();
    let bar = placed(
        &cuboid([10., -3., -3.], [18., 3., 3.]).unwrap(),
        std::f64::consts::FRAC_PI_4,
        [0., 11., 20.],
    );
    let ridge = boolean(&rounded_block(), &bar, "union").unwrap();
    // The bottom of the box touches the crest and cuts a boss.
    let boss = moved(&cylinder(3., 10.).unwrap(), [28., 15., 18.]);
    let part = boolean(&ridge, &boss, "union").unwrap();
    let over = cuboid([-5., -5., crest], [60., 60., 40.]).unwrap();
    let cut = boolean(&part, &over, "difference").unwrap();
    let want = volume(&part) - 9. * std::f64::consts::PI * (28. - crest);
    assert!((volume(&cut) - want).abs() < 1e-3);
    // The crest runs through the middle of the bottom of a box.
    let stand = cuboid([8., 5., crest], [20., 17., crest + 5.]).unwrap();
    for (a, b) in [(&ridge, &stand), (&stand, &ridge)] {
        let same = boolean(a, b, "difference").unwrap();
        assert!((volume(&same) - volume(a)).abs() < 1e-3);
    }
}

#[test]
fn a_tube_ends_on_a_pipe() {
    let pipe = placed(
        &cylinder(6., 40.).unwrap(),
        std::f64::consts::FRAC_PI_2,
        [0., 20., 20.],
    );
    let bar = |half: f64| cuboid([-half, -half, 0.], [half, half, 27.3]).unwrap();
    // Corners of the hole lie level with one another on the ends.
    let square = boolean(&bar(3.), &bar(1.), "difference").unwrap();
    parts(&square, &pipe);
    let round = moved(&tube(3., 1.5, 27.3).unwrap(), [0., 0., 13.65]);
    let low = volume(&round) / 27.3;
    for tool in [round.clone(), moved(&round, [0., 0., -13.65])] {
        let cut = boolean(&tool, &pipe, "difference").unwrap();
        assert!(volume(&cut) < volume(&tool) - low);
    }
}
