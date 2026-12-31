//! Holes of a shell filled with one face, whatever the number of their sides.
use brep_core::direct_edit::{FillJoin, FillOptions, FillReport, fill_holes, reface};
use brep_core::edge_finish::{Finish, finish_edges};
use brep_core::{Model, analysis, boolean, cuboid, cylinder, edge_tangency, sphere, transform};
use nurbs_core::foundation::guards::Budget;
use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::PI;

type V3 = [f64; 3];

fn fill(model: &Model, picked: Option<&[usize]>, join: FillJoin) -> FillReport {
    let options = FillOptions {
        join,
        max_angle_rad: 0.01,
        max_tolerance_mm: 1e-4,
    };
    let budget = Budget::with_iterations(50_000_000).unwrap();
    let report = fill_holes(model, picked, options, &budget).unwrap();
    report.model.validate().unwrap();
    report.model.validate_continuous(1_000_000).unwrap();
    report
}

/// Every edge between a new face and its neighbour, checked over its whole length.
fn touches(report: &FillReport, sine: f64) {
    let faces: Vec<usize> = (report.filled.iter())
        .map(|f| (report.model.1.faces.iter().position(|id| *id == f.face)).unwrap())
        .collect();
    for face in faces {
        for coedge in &report.model.loops[report.model.faces[face].outer].coedges {
            let limits = edge_tangency::Limits {
                tolerance_mm: 2. * report.tolerance_mm,
                max_sine_squared: sine * sine,
                agreement_cells: 100_000,
                normal_cells: 100_000,
                normal_spans: 100_000,
            };
            let found = edge_tangency::inspect(&report.model, coedge.edge, limits).unwrap();
            assert!(found.contact.positions_proven);
            assert!(found.contact.tangent_planes_proven);
        }
    }
}

/// The angle to the neighbours, seen at many places of all edges.
fn largest_angle(report: &FillReport) -> f64 {
    let model = &report.model;
    let normal = |face: usize, curve: &nurbs_core::curve::Curve, share: f64| {
        let [a, b] = curve.domain();
        let uv = curve.evaluate(a + (b - a) * share).unwrap().point;
        let surface = model.faces[face].surface.evaluate(uv[0], uv[1]).unwrap();
        let (u, v) = surface.first_derivatives().unwrap();
        let n =
            [0, 1, 2].map(|k| u[(k + 1) % 3] * v[(k + 2) % 3] - u[(k + 2) % 3] * v[(k + 1) % 3]);
        let length = n[0].hypot(n[1]).hypot(n[2]);
        n.map(|x| x / length)
    };
    let mut most = 0f64;
    let new = model.faces.len() - 1;
    for own in &model.loops[model.faces[new].outer].coedges {
        let (face, other) = (0..new)
            .find_map(|f| {
                let ring = &model.loops[model.faces[f].outer].coedges;
                Some((f, ring.iter().find(|c| c.edge == own.edge)?))
            })
            .unwrap();
        for i in 1..1000 {
            let share = f64::from(i) / 1000.;
            let there = if own.reversed == other.reversed {
                share
            } else {
                1. - share
            };
            let (a, b) = (
                normal(new, &own.pcurve, share),
                normal(face, &other.pcurve, there),
            );
            let cosine: f64 = (0..3).map(|k| a[k] * b[k]).sum();
            let across = [0, 1, 2].map(|k| a[k] - cosine * b[k]);
            most = most.max(across[0].hypot(across[1]).hypot(across[2]));
        }
    }
    most
}

fn numbers(used: BTreeSet<usize>) -> BTreeMap<usize, usize> {
    used.into_iter()
        .enumerate()
        .map(|(new, old)| (old, new))
        .collect()
}

/// The open shell that is left without some faces of a body.
fn without(body: &Model, gone: &[usize]) -> Model {
    let mut open = body.clone();
    open.bodies.clear();
    let mut shell = open.shells.remove(0);
    shell.closed = false;
    shell.faces.retain(|f| !gone.contains(&f.face));
    (open.faces, open.loops) = (Vec::new(), Vec::new());
    for (new, used) in shell.faces.iter_mut().enumerate() {
        let mut face = body.faces[used.face].clone();
        for wire in std::iter::once(&mut face.outer).chain(&mut face.holes) {
            open.loops.push(body.loops[*wire].clone());
            *wire = open.loops.len() - 1;
        }
        open.faces.push(face);
        used.face = new;
    }
    // Pieces that do not hang together are shells of their own.
    let mut left = std::mem::take(&mut shell.faces);
    while !left.is_empty() {
        let mut own = vec![left.remove(0)];
        let mut seen = 0;
        while seen < own.len() {
            let around = |face: usize| -> BTreeSet<usize> {
                let face = &open.faces[face];
                std::iter::once(&face.outer)
                    .chain(&face.holes)
                    .flat_map(|w| open.loops[*w].coedges.iter().map(|c| c.edge))
                    .collect()
            };
            let edges = around(own[seen].face);
            let (more, rest) = (left.into_iter())
                .partition(|u: &brep_topology::FaceUse| !around(u.face).is_disjoint(&edges));
            own.extend::<Vec<_>>(more);
            left = rest;
            seen += 1;
        }
        open.shells.push(brep_topology::Shell {
            faces: own,
            closed: false,
        });
    }
    let edges = numbers(
        open.loops
            .iter()
            .flat_map(|l| l.coedges.iter().map(|c| c.edge))
            .collect(),
    );
    open.edges = edges.keys().map(|e| body.edges[*e].clone()).collect();
    for coedge in open.loops.iter_mut().flat_map(|l| &mut l.coedges) {
        coedge.edge = edges[&coedge.edge];
    }
    let vertices = numbers(open.edges.iter().flat_map(|e| e.vertices).collect());
    open.vertices = vertices.keys().map(|v| body.vertices[*v].clone()).collect();
    for vertex in open.edges.iter_mut().flat_map(|e| &mut e.vertices) {
        *vertex = vertices[vertex];
    }
    open.rebuild_topology_ids();
    open.validate().unwrap();
    open
}

/// Faces whose whole outline lies where it is asked for.
fn faces(model: &Model, wanted: impl Fn(V3) -> bool) -> Vec<usize> {
    let on = |edge: usize| {
        let curve = &model.edges[edge].curve;
        let [a, b] = curve.domain();
        (0..=8).all(|i| {
            let p = curve
                .evaluate(a + (b - a) * f64::from(i) / 8.)
                .unwrap()
                .point;
            wanted([p[0], p[1], p[2]])
        })
    };
    (0..model.faces.len())
        .filter(|f| {
            model.loops[model.faces[*f].outer]
                .coedges
                .iter()
                .all(|c| on(c.edge))
        })
        .collect()
}

fn volume(model: &Model) -> f64 {
    analysis::mass_properties(model, 1e-5, 20_000_000)
        .unwrap()
        .signed_volume_mm3
}

fn near(value: f64, wanted: f64, within: f64) {
    assert!(
        (value - wanted).abs() <= within,
        "{value} instead of {wanted}"
    );
}

fn solid(report: &FillReport) {
    assert!(report.skipped.is_empty(), "{:?}", report.skipped);
    assert_eq!(report.not_solid, None);
    assert_eq!(report.model.bodies.len(), 1);
}

fn finished_cube(finish: Finish) -> Model {
    let cube = cuboid([0.; 3], [20.; 3]).unwrap();
    let all: Vec<usize> = (0..12).collect();
    finish_edges(&cube, &all, finish).unwrap().model
}

fn round_cube() -> Model {
    finished_cube(Finish::Round { radius_mm: 4. })
}

#[test]
fn flat_sides_of_a_box_come_back() {
    let cube = cuboid([0.; 3], [10., 20., 30.]).unwrap();
    for side in 0..6 {
        let report = fill(&without(&cube, &[side]), None, FillJoin::Best);
        solid(&report);
        assert!(!report.filled[0].smooth);
        assert_eq!(report.tolerance_mm, cube.tolerance_mm);
        near(volume(&report.model), 6000., 1e-6);
    }
    // The three sides at a corner leave six edges that no plane holds.
    let sides: Vec<usize> = (0..3)
        .flat_map(|k| faces(&cube, |p| p[k] == [10., 20., 30.][k]))
        .collect();
    let report = fill(&without(&cube, &sides), None, FillJoin::Best);
    solid(&report);
    // Of two sides the surface would have to stand upright at both ends.
    let refused = fill(&without(&cube, &sides[1..]), None, FillJoin::Best);
    assert!(refused.skipped[0].reason.contains("bends too much"));
    assert_eq!(report.filled[0].edges.len(), 6);
}

#[test]
fn a_ball_corner_goes_on_smoothly() {
    let body = round_cube();
    let corner = faces(&body, |p| p.iter().all(|x| *x > 15.9));
    assert_eq!(corner.len(), 1);
    let open = without(&body, &corner);
    let report = fill(&open, None, FillJoin::Smooth);
    solid(&report);
    assert_eq!(report.filled[0].edges.len(), 3);
    assert!(report.tolerance_mm < 5e-6);
    assert!(largest_angle(&report) < 1e-4);
    // The face bends less than the ball and stands a little out of it.
    near(volume(&report.model), volume(&body), 3.);
    let sharp = fill(&open, None, FillJoin::Sharp);
    solid(&sharp);
    assert_eq!(sharp.filled[0].angle_rad, None);
    assert!(volume(&sharp.model) < volume(&body));
}

#[test]
fn walls_around_a_hole_are_closed_over() {
    let ball = sphere(10.).unwrap();
    let bar = cuboid([-3., -2., -20.], [3., 2., 20.]).unwrap();
    let body = boolean(&ball, &bar, "difference").unwrap();
    let walls = faces(&body, |p| p[0].abs() < 3.1 && p[1].abs() < 2.1);
    let report = fill(&without(&body, &walls), None, FillJoin::Best);
    solid(&report);
    assert_eq!(report.filled.len(), 2);
    assert!(report.filled.iter().all(|f| f.smooth && f.edges.len() == 8));
    touches(&report, 1e-3);
    near(volume(&report.model), 4000. / 3. * PI, 0.3);
}

#[test]
fn a_drill_across_a_shaft_is_closed_over() {
    let shaft = cylinder(10., 40.).unwrap();
    let turn = [
        [0., 0., 1., -20.],
        [0., 1., 0., 0.],
        [-1., 0., 0., 20.],
        [0., 0., 0., 1.],
    ];
    let drill = transform::affine(&cylinder(3., 40.).unwrap(), turn).unwrap();
    let body = boolean(&shaft, &drill, "difference").unwrap();
    let walls = faces(&body, |p| p[1].hypot(p[2] - 20.) < 3. + 1e-6);
    let report = fill(&without(&body, &walls), None, FillJoin::Best);
    solid(&report);
    assert!(report.filled.iter().all(|f| f.smooth));
    touches(&report, 1e-3);
    near(volume(&report.model), 4000. * PI, 0.3);
}

#[test]
fn many_sides_with_sharp_edges() {
    let around = |body: &Model| {
        let gone: BTreeSet<usize> = [[0, 1], [1, 2], [2, 0]]
            .into_iter()
            .flat_map(|[a, b]| faces(body, |p| p[a] > 15.9 && p[b] > 15.9))
            .collect();
        without(body, &gone.into_iter().collect::<Vec<_>>())
    };
    let open = around(&finished_cube(Finish::Bevel { distance_mm: 4. }));
    let report = fill(&open, None, FillJoin::Best);
    solid(&report);
    assert!(report.filled[0].edges.len() >= 9);
    assert!(!report.filled[0].smooth);
    let refused = fill(&open, None, FillJoin::Smooth);
    assert!(refused.filled.is_empty() && refused.model.bodies.is_empty());
    // Beside rounds the face would leave the body through a corner that it only touches.
    let refused = fill(&around(&round_cube()), None, FillJoin::Best);
    assert!(
        refused.skipped[0]
            .reason
            .contains("run through another part")
    );
}

#[test]
fn what_is_not_a_hole_stays_open() {
    // The cap of a ball alone: its edge is no hole, but may be closed when picked.
    let cut = cuboid([-20., -20., 8.], [20., 20., 20.]).unwrap();
    let body = boolean(&sphere(10.).unwrap(), &cut, "intersection").unwrap();
    let flat = faces(&body, |p| p[2] < 8. + 1e-6);
    let flat: Vec<usize> = (flat.into_iter())
        .filter(|f| {
            body.faces[*f]
                .surface
                .control_points
                .iter()
                .flatten()
                .all(|p| p[2] < 8.1)
        })
        .collect();
    let sheet = without(&body, &flat);
    let report = fill(&sheet, None, FillJoin::Best);
    assert!(report.filled.is_empty());
    assert!(report.skipped[0].reason.contains("outer edge"));
    let all: Vec<usize> = (0..sheet.edges.len()).collect();
    let lens = fill(&sheet, Some(&all), FillJoin::Best);
    solid(&lens);
    near(volume(&lens.model), 4. * PI * (10. - 2. / 3.), 1e-2);
    // A part of the outline is not enough.
    let part = fill(&sheet, Some(&all[..1]), FillJoin::Best);
    assert!(part.filled.is_empty());
    assert!(part.skipped[0].reason.contains("one closed outline"));
}

#[test]
fn faces_of_a_body_give_way_to_one() {
    let options = |join| FillOptions {
        join,
        max_angle_rad: 0.01,
        max_tolerance_mm: 1e-4,
    };
    let budget = Budget::with_iterations(50_000_000).unwrap();
    let body = round_cube();
    let corner: BTreeSet<usize> = faces(&body, |p| p.iter().all(|x| *x > 15.9))
        .into_iter()
        .collect();
    let report = reface(&body, &corner, options(FillJoin::Smooth), &budget).unwrap();
    assert_eq!(report.model.faces.len(), body.faces.len());
    assert!(report.model.persistent_naming_complete());
    assert!(largest_angle(&report) < 1e-4);
    near(volume(&report.model), volume(&body), 3.);

    // Both mouths of a hole through a plate are closed by one step each.
    let plate = cuboid([-20., -20., 0.], [20., 20., 5.]).unwrap();
    let body = boolean(&plate, &cylinder(6., 5.).unwrap(), "difference").unwrap();
    let wall: BTreeSet<usize> = faces(&body, |p| p[0].hypot(p[1]) < 6.1)
        .into_iter()
        .collect();
    let report = reface(&body, &wall, options(FillJoin::Best), &budget).unwrap();
    assert!(report.filled.len() == 2 && report.filled.iter().all(|f| f.smooth));
    near(volume(&report.model), 8000., 1e-6);

    // Between the bottom of a plate and a post on it the face goes round the post.
    let post = transform::affine(
        &cylinder(3., 30.).unwrap(),
        [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 2.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap();
    let body = boolean(&plate, &post, "union").unwrap();
    let base: BTreeSet<usize> = faces(&body, |p| p[2] < 5.1).into_iter().collect();
    let sides: BTreeSet<usize> = base
        .into_iter()
        .filter(|f| {
            let ring = &body.loops[body.faces[*f].outer].coedges;
            ring.iter().any(|c| {
                let p = body.edges[c.edge]
                    .curve
                    .evaluate(body.edges[c.edge].curve.domain()[0])
                    .unwrap()
                    .point;
                p[2] > 1.
            })
        })
        .collect();
    let report = reface(&body, &sides, options(FillJoin::Best), &budget).unwrap();
    assert_eq!(report.filled.len(), 1);
    assert_eq!(report.model.faces.last().unwrap().holes.len(), 1);
    let left = volume(&report.model);
    assert!(left > 27. * 9. * PI && left < volume(&body));
}

fn moved(body: &Model, by: V3) -> Model {
    let row = |k: usize| std::array::from_fn(|i| if i == 3 { by[k] } else { f64::from(i == k) });
    transform::affine(body, [row(0), row(1), row(2), [0., 0., 0., 1.]]).unwrap()
}

fn replaced(
    body: &Model,
    gone: impl IntoIterator<Item = usize>,
    join: FillJoin,
) -> Result<FillReport, String> {
    let options = FillOptions {
        join,
        max_angle_rad: 0.01,
        max_tolerance_mm: 1e-4,
    };
    let budget = Budget::with_iterations(50_000_000).unwrap();
    reface(body, &gone.into_iter().collect(), options, &budget).map_err(|e| e.message)
}

#[test]
fn a_flat_face_keeps_the_holes_in_it() {
    let plate = cuboid([-20., -20., 0.], [20., 20., 5.]).unwrap();
    let body = boolean(&plate, &cylinder(6., 5.).unwrap(), "difference").unwrap();
    let top = faces(&body, |p| p[2] > 4.9);
    assert_eq!(body.faces[top[0]].holes.len(), 1);
    let report = replaced(&body, top, FillJoin::Best).unwrap();
    assert_eq!(report.filled.len(), 1);
    assert_eq!(report.model.faces.last().unwrap().holes.len(), 1);
    near(volume(&report.model), 8000. - 180. * PI, 1e-3);
}

#[test]
fn what_is_left_makes_bodies_and_cavities() {
    let cube = cuboid([0.; 3], [20.; 3]).unwrap();
    let outside = |p: V3| p.iter().any(|x| *x < 1e-6 || *x > 20. - 1e-6);
    // The walls of a pocket alone are no body, only a hollow.
    let deep = cuboid([5.; 3], [15., 15., 25.]).unwrap();
    let pocket = boolean(&cube, &deep, "difference").unwrap();
    let walls = faces(&pocket, |p| {
        p[0] > 1. && p[0] < 19. && p[1] > 1. && p[1] < 19.
    });
    let gone = (0..pocket.faces.len()).filter(|f| !walls.contains(f));
    let refused = replaced(&pocket, gone, FillJoin::Sharp).unwrap_err();
    assert!(refused.contains("only a hollow"), "{refused}");

    // A cavity without the way into it, and a body without its cavity.
    let inner = cuboid([5.; 3], [15.; 3]).unwrap();
    let hollow = boolean(&cube, &inner, "difference").unwrap();
    let way = cuboid([8., 8., 12.], [12., 12., 25.]).unwrap();
    let vented = boolean(&hollow, &way, "difference").unwrap();
    assert_eq!(vented.shells.len(), 1);
    let walls = faces(&vented, |p| {
        p[2] > 14.9 && (p[0] - 10.).abs().max((p[1] - 10.).abs()) < 2.1
    });
    let closed = replaced(&vented, walls, FillJoin::Best).unwrap().model;
    assert_eq!((closed.bodies.len(), closed.shells.len()), (1, 2));
    assert_eq!(closed.bodies[0].inner_shells.len(), 1);
    near(volume(&closed), 7000., 1e-6);
    let full = replaced(&hollow, faces(&hollow, |p| !outside(p)), FillJoin::Best).unwrap();
    assert!(full.filled.is_empty() && full.model.shells.len() == 1);
    near(volume(&full.model), 8000., 1e-6);

    // Two blocks without the bar between them.
    let blocks = boolean(&cube, &moved(&cube, [40., 0., 0.]), "union").unwrap();
    let bar = cuboid([10., 8., 8.], [50., 12., 12.]).unwrap();
    let joined = boolean(&blocks, &bar, "union").unwrap();
    let sides = faces(&joined, |p| {
        p[0] > 19.9 && p[0] < 40.1 && p[1] > 7.9 && p[1] < 12.1
    });
    let apart = replaced(&joined, sides, FillJoin::Best).unwrap().model;
    assert_eq!(apart.bodies.len(), 2);
    near(volume(&apart), 16000., 1e-6);
}

#[test]
fn faces_that_touch_in_a_corner_only() {
    // A cube cut through three of its corners, where four faces meet then.
    let [a, b, c] = [2f64, 6., 3.].map(|x| x.sqrt().recip());
    let turn = [
        [a, b, c, 40. / 3.],
        [-a, b, c, 40. / 3.],
        [0., -2. * b, c, 40. / 3.],
        [0., 0., 0., 1.],
    ];
    let half = cuboid([-60., -60., 0.], [60.; 3]).unwrap();
    let half = transform::affine(&half, turn).unwrap();
    let cube = cuboid([0.; 3], [20.; 3]).unwrap();
    let body = boolean(&cube, &half, "difference").unwrap();
    let around = |f: usize| -> BTreeSet<usize> {
        let ring = &body.loops[body.faces[f].outer].coedges;
        ring.iter()
            .flat_map(|c| body.edges[c.edge].vertices)
            .collect()
    };
    let beside = |f: usize, g: usize| {
        let of = |f: usize| -> BTreeSet<usize> {
            let ring = &body.loops[body.faces[f].outer].coedges;
            ring.iter().map(|c| c.edge).collect()
        };
        !of(f).is_disjoint(&of(g))
    };
    let all = body.faces.len();
    let pair = (0..all)
        .flat_map(|f| (f + 1..all).map(move |g| [f, g]))
        .find(|[f, g]| !beside(*f, *g) && !around(*f).is_disjoint(&around(*g)))
        .unwrap();
    let report = replaced(&body, pair, FillJoin::Sharp).unwrap();
    assert_eq!(report.filled.len(), 2);
    near(volume(&report.model), volume(&body), 1e-6);
}

#[test]
fn the_shape_does_not_hang_on_the_tolerance() {
    let body = round_cube();
    let corner = faces(&body, |p| p.iter().all(|x| *x > 15.9));
    let farthest = |tolerance: f64| {
        let mut body = body.clone();
        body.tolerance_mm = tolerance;
        let made = replaced(&body, corner.clone(), FillJoin::Smooth)
            .unwrap()
            .model;
        let surface = &made.faces.last().unwrap().surface;
        let places =
            (0..=40).flat_map(|i| (0..=40).map(move |j| [i, j].map(|n| f64::from(n) / 40.)));
        // Only the part over the corner itself.
        places
            .map(|[u, v]| surface.evaluate(u, v).unwrap().point)
            .filter(|p| p.iter().all(|x| *x > 16.))
            .map(|p| p.iter().map(|x| (x - 16.).powi(2)).sum::<f64>().sqrt())
            .fold(0., f64::max)
    };
    let (fine, coarse) = (farthest(1e-7), farthest(1e-4));
    assert!(fine < 4.2 && coarse < 4.2, "{fine} {coarse}");
}

/// A flat face through corners, counterclockwise from outside, with its own edges kept in
/// a table.
fn flat(model: &mut Model, known: &mut BTreeMap<[usize; 2], usize>, rings: &[Vec<usize>]) {
    let line = |a: &[f64], b: &[f64]| nurbs_core::curve::Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1.; 2],
        periodic: false,
    };
    let points: Vec<V3> = model.vertices.iter().map(|v| v.point).collect();
    let point = |i: usize| points[i];
    let sub = |a: V3, b: V3| -> V3 { std::array::from_fn(|k| a[k] - b[k]) };
    let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: V3, b: V3| -> V3 {
        std::array::from_fn(|k| a[(k + 1) % 3] * b[(k + 2) % 3] - a[(k + 2) % 3] * b[(k + 1) % 3])
    };
    let unit = |a: V3| a.map(|c| c / dot(a, a).sqrt());
    let ring = &rings[0];
    let o = point(ring[0]);
    let x = unit(sub(point(ring[1]), o));
    let area = (1..ring.len() - 1).fold([0.; 3], |m, i| {
        let c = cross(sub(point(ring[i]), o), sub(point(ring[i + 1]), o));
        std::array::from_fn(|k| m[k] + c[k])
    });
    let y = cross(unit(area), x);
    let flat = |i: usize| [dot(sub(point(i), o), x), dot(sub(point(i), o), y)];
    let all: Vec<[f64; 2]> = ring.iter().map(|i| flat(*i)).collect();
    let low = [0, 1].map(|k| all.iter().map(|p| p[k]).fold(f64::INFINITY, f64::min));
    let high = [0, 1].map(|k| all.iter().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max));
    let place =
        |u: f64, v: f64| -> Vec<f64> { (0..3).map(|k| o[k] + u * x[k] + v * y[k]).collect() };
    let surface = nurbs_core::surface::Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![place(low[0], low[1]), place(low[0], high[1])],
            vec![place(high[0], low[1]), place(high[0], high[1])],
        ],
        weights: vec![vec![1.; 2]; 2],
        periodic_u: false,
        periodic_v: false,
    };
    let share = |i: usize| {
        let p = flat(i);
        [0, 1].map(|k| (p[k] - low[k]) / (high[k] - low[k]))
    };
    let mut wires = Vec::new();
    for ring in rings {
        let coedges = (0..ring.len())
            .map(|i| {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                let edge = *known.entry([a.min(b), a.max(b)]).or_insert_with(|| {
                    model.edges.push(brep_topology::Edge {
                        degenerate: false,
                        vertices: [a, b],
                        curve: line(&point(a), &point(b)),
                    });
                    model.edges.len() - 1
                });
                let back = model.edges[edge].vertices != [a, b];
                brep_topology::Coedge::new(edge, back, line(&share(a), &share(b)))
            })
            .collect();
        wires.push(brep_topology::Loop { coedges });
    }
    let first = model.loops.len();
    model.loops.extend(wires);
    model.faces.push(brep_topology::Face {
        surface,
        outer: first,
        holes: (first + 1..first + rings.len()).collect(),
    });
}

#[test]
fn a_void_with_slanted_sides_is_not_closed_over() {
    // A block with a roof and a void in the shape of a pyramid that goes up into it.
    for (tip, start) in (0..12).map(|i| ([22., 25., 30., 24.][i % 4], i / 4)) {
        let mut model = Model::empty(1e-7).unwrap();
        let corners = |h: f64, r: f64| [[-r, -r, h], [r, -r, h], [r, r, h], [-r, r, h]];
        let points = [
            &corners(0., 10.)[..],
            &corners(20., 10.),
            &[[0., 0., 35.]],
            &corners(0., 7.),
            &[[0., 0., tip]],
        ]
        .concat();
        model.vertices = (points.into_iter())
            .map(|point| brep_topology::Vertex { point })
            .collect();
        let mut known = BTreeMap::new();
        let mut put = |rings: &[Vec<usize>]| flat(&mut model, &mut known, rings);
        put(&[vec![0, 3, 2, 1], vec![9, 10, 11, 12]]);
        for i in 0..4 {
            let j = (i + 1) % 4;
            put(&[vec![i, j, 4 + j, 4 + i]]);
        }
        for i in 0..4 {
            put(&[vec![4 + i, 4 + (i + 1) % 4, 8]]);
        }
        for i in 0..4 {
            let mut side = vec![9 + (i + 1) % 4, 9 + i, 13];
            side.rotate_left(start);
            put(&[side]);
        }
        let uses = (0..model.faces.len()).map(|face| brep_topology::FaceUse {
            face,
            reversed: false,
        });
        model.shells.push(brep_topology::Shell {
            faces: uses.collect(),
            closed: true,
        });
        model.bodies.push(brep_topology::Body {
            outer_shell: 0,
            inner_shells: vec![],
        });
        model.rebuild_topology_ids();
        model.validate().unwrap();
        near(volume(&model), 8000. + 2000. - 196. * tip / 3., 1e-6);
        let message = replaced(&model, 5..9, FillJoin::Sharp).err().unwrap();
        assert!(message.contains("another part"), "{tip} {start} {message}");
    }
}

#[test]
fn tops_in_one_plane() {
    // A cup with a pin as high as its rim, with the pin's top renewed too.
    let cup = boolean(
        &cuboid([0.; 3], [20., 20., 10.]).unwrap(),
        &cuboid([4., 4., 3.], [16., 16., 15.]).unwrap(),
        "difference",
    )
    .unwrap();
    let pins = [
        moved(&cylinder(2., 8.).unwrap(), [10., 10., 2.]),
        cuboid([8., 8., 2.], [12., 12., 10.]).unwrap(),
    ];
    for pin in pins {
        let body = boolean(&cup, &pin, "union").unwrap();
        let tops = faces(&body, |p| (p[2] - 10.).abs() < 1e-6);
        assert_eq!(tops.len(), 2);
        let report = replaced(&body, tops.iter().copied(), FillJoin::Best).unwrap();
        near(volume(&report.model), volume(&body), 1e-6);
        // The same as an open sheet, whose pin and pocket hang together with the rim no more.
        let report = fill(&without(&body, &tops), None, FillJoin::Best);
        solid(&report);
        near(volume(&report.model), volume(&body), 1e-6);
    }
}
