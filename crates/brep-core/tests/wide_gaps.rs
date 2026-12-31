//! Gaps wider than the tolerance between separate surfaces.
use brep_core::direct_edit::{GapBudget, GapReport, close_gaps};
use brep_core::feature_ops::freeform;
use brep_core::{Model, solid_audit};
use nurbs_core::foundation::guards::Budget;
use nurbs_core::surface::Surface;

#[path = "common/full_periodic_cylinder.rs"]
mod full_periodic_cylinder;

type V3 = [f64; 3];

fn patch(rows: &[Vec<V3>]) -> Surface {
    let knots = |n: usize| {
        let degree = (n - 1).min(3);
        [vec![0.; degree + 1], vec![1.; degree + 1]].concat()
    };
    Surface {
        degree_u: rows.len() - 1,
        degree_v: rows[0].len() - 1,
        knots_u: knots(rows.len()),
        knots_v: knots(rows[0].len()),
        control_points: rows
            .iter()
            .map(|r| r.iter().map(|p| p.to_vec()).collect())
            .collect(),
        weights: rows.iter().map(|r| vec![1.; r.len()]).collect(),
        periodic_u: false,
        periodic_v: false,
    }
}

fn flat(corner: V3, u: V3, v: V3) -> Surface {
    let at = |a: f64, b: f64| [0, 1, 2].map(|i| corner[i] + a * u[i] + b * v[i]);
    patch(&[vec![at(0., 0.), at(0., 1.)], vec![at(1., 0.), at(1., 1.)]])
}

/// Six sides of a box looking outwards, each short of its edges by `gap`.
fn sides(size: V3, gap: f64) -> Vec<Surface> {
    let [x, y, z] = size;
    let shrunk = |corner: V3, u: V3, v: V3| {
        let cut = |d: V3| {
            d.map(|c: f64| {
                if c == 0. {
                    0.
                } else {
                    c - 2. * gap * c.signum()
                }
            })
        };
        let shift = [0, 1, 2]
            .map(|i| corner[i] + gap * (u[i] + v[i]).signum() * f64::from(u[i] + v[i] != 0.));
        flat(shift, cut(u), cut(v))
    };
    vec![
        shrunk([0., 0., 0.], [0., y, 0.], [x, 0., 0.]),
        shrunk([0., 0., z], [x, 0., 0.], [0., y, 0.]),
        shrunk([0., 0., 0.], [x, 0., 0.], [0., 0., z]),
        shrunk([0., y, 0.], [0., 0., z], [x, 0., 0.]),
        shrunk([0., 0., 0.], [0., 0., z], [0., y, 0.]),
        shrunk([x, 0., 0.], [0., y, 0.], [0., 0., z]),
    ]
}

fn joined(surfaces: &[Surface]) -> Model {
    let parts = surfaces
        .iter()
        .map(|s| freeform::sheet(s, 1e-6).unwrap())
        .collect();
    Model::sheet_compound(parts).unwrap().0
}

fn close(model: &Model, gap: f64) -> GapReport {
    let limits = GapBudget {
        max_gap_mm: gap,
        max_move_mm: 4. * gap,
        max_pair_checks: 1_000_000,
    };
    let report = close_gaps(model, limits, &Budget::default()).unwrap();
    report.model.validate().unwrap();
    report.model.validate_continuous(1_000_000).unwrap();
    report
}

fn volume(report: &GapReport) -> f64 {
    assert_eq!(report.free_edges, 0, "{:?}", report.skipped);
    assert_eq!(report.model.shells.len(), 1);
    assert!(report.model.shells[0].closed);
    assert_eq!(report.not_solid, None);
    solid_audit::audit_solid(&report.model).unwrap();
    brep_core::analysis::mass_properties(&report.model, 1e-6, 500_000)
        .unwrap()
        .signed_volume_mm3
}

#[test]
fn six_separate_sides_become_a_box() {
    let source = joined(&sides([10., 8., 6.], 0.05));
    let report = close(&source, 0.2);
    assert_eq!(report.met.len(), 12);
    assert!((report.moved_mm - 0.05 * 2f64.sqrt()).abs() < 1e-9);
    assert!((volume(&report) - 480.).abs() < 1e-8);
}

#[test]
fn a_box_seen_from_inside_is_turned() {
    let mut source = joined(&sides([10., 8., 6.], 0.05));
    for shell in &mut source.shells {
        for face in &mut shell.faces {
            face.reversed = !face.reversed;
        }
    }
    assert!((volume(&close(&source, 0.2)) - 480.).abs() < 1e-8);
}

#[test]
fn a_curved_lid_is_continued_to_the_walls() {
    // z = 6 + a bump, short of the walls; the walls are too high.
    let mut surfaces = sides([10., 8., 6.], 0.);
    let bump = |x: f64, y: f64| 6. + 0.02 * x * (10. - x) + 0.01 * y * (8. - y);
    let node = |i: usize, n: usize, size: f64| 0.05 + (size - 0.1) * i as f64 / n as f64;
    // Bezier ordinates of a polynomial of degree two in each direction.
    let mut lid = vec![vec![[0.; 3]; 3]; 3];
    for (i, row) in lid.iter_mut().enumerate() {
        for (j, p) in row.iter_mut().enumerate() {
            let polar = |k: usize, size: f64, scale: f64| {
                let [a, b] = [node(0, 1, size), node(1, 1, size)];
                let (s, t) = [(a, a), (a, b), (b, b)][k];
                scale * (size * (s + t) / 2. - s * t)
            };
            let z = 6. + polar(i, 10., 0.02) + polar(j, 8., 0.01);
            *p = [node(i, 2, 10.), node(j, 2, 8.), z];
        }
    }
    surfaces[1] = patch(&lid);
    let report = close(&joined(&surfaces), 0.7);
    let mut expected = 0.;
    let n = 400;
    for i in 0..n {
        for j in 0..n {
            let [x, y] = [
                10. * (f64::from(i) + 0.5) / 400.,
                8. * (f64::from(j) + 0.5) / 400.,
            ];
            expected += bump(x, y) * 80. / f64::from(n * n);
        }
    }
    let found = volume(&report);
    assert!(
        (found - expected).abs() < 1e-3,
        "{found} {expected} {:?}",
        report.skipped
    );
}

#[test]
fn a_wall_beside_two_halves_is_divided() {
    let mut surfaces = sides([10., 8., 6.], 0.);
    surfaces[1] = flat([0.03, 0.03, 6.], [5., 0., 0.], [0., 7.94, 0.]);
    surfaces.push(flat([5.03, 0.03, 6.], [4.94, 0., 0.], [0., 7.94, 0.]));
    let report = close(&joined(&surfaces), 0.1);
    assert_eq!(report.split_edges, 2);
    assert!((volume(&report) - 480.).abs() < 1e-8);
}

#[test]
fn a_slit_in_a_smooth_wall_is_closed_along_one_side() {
    let mut surfaces = sides([10., 8., 6.], 0.02);
    surfaces[1] = flat([0.02, 0.02, 6.], [4.9, 0., 0.], [0., 7.96, 0.]);
    surfaces.push(flat([4.97, 0.02, 6.], [5.01, 0., 0.], [0., 7.96, 0.]));
    let report = close(&joined(&surfaces), 0.1);
    assert!((volume(&report) - 480.).abs() < 1e-8);
}

#[test]
fn what_does_not_meet_stays_open_with_a_reason() {
    // The second plane is parallel and lies higher: no common curve.
    let model = joined(&[
        flat([0., 0., 0.], [10., 0., 0.], [0., 8., 0.]),
        flat([10., 0., 0.05], [10., 0., 0.], [0., 8., 0.]),
    ]);
    let report = close(&model, 0.1);
    assert_eq!((report.met.len(), report.skipped.len()), (0, 1));
    assert!(report.skipped[0].reason.contains("nearly parallel"));
    assert_eq!(report.free_edges, 8);
    // Three edges at one place: no pair is preferred.
    let model = joined(&[
        flat([0., 0., 0.], [10., 0., 0.], [0., 8., 0.]),
        flat([10.05, 0., 0.], [0., 0., 6.], [0., 8., 0.]),
        flat([10., 0., -0.05], [0., 0., -6.], [0., 8., 0.]),
    ]);
    let report = close(&model, 0.1);
    assert!(report.met.is_empty());
    assert!(
        report
            .skipped
            .iter()
            .any(|s| s.reason.contains("about as near"))
    );
}

#[test]
fn the_gap_must_be_a_sensible_length() {
    let model = joined(&sides([10., 8., 6.], 0.05));
    for (gap, reach) in [(0., 1.), (f64::NAN, 1.), (1., 0.5)] {
        let limits = GapBudget {
            max_gap_mm: gap,
            max_move_mm: reach,
            max_pair_checks: 1000,
        };
        assert!(close_gaps(&model, limits, &Budget::default()).is_err());
    }
}

/// One face of a cylinder of radius 1 and height 2 with a single seam, moved.
fn piece(face: usize, moved: impl Fn(V3) -> V3) -> Model {
    let mut whole = full_periodic_cylinder::source();
    whole.bodies.clear();
    let mut one = whole.clone();
    one.faces = vec![whole.faces[face].clone()];
    one.loops = vec![whole.loops[one.faces[0].outer].clone()];
    one.faces[0].outer = 0;
    one.shells[0].faces.retain(|f| f.face == face);
    one.shells[0].faces[0].face = 0;
    one.shells[0].closed = false;
    let used: Vec<usize> = (0..whole.edges.len())
        .filter(|e| one.loops[0].coedges.iter().any(|c| c.edge == *e))
        .collect();
    one.edges = used.iter().map(|&e| whole.edges[e].clone()).collect();
    for c in &mut one.loops[0].coedges {
        c.edge = used.iter().position(|e| *e == c.edge).unwrap();
    }
    let ends: Vec<usize> = (0..whole.vertices.len())
        .filter(|v| one.edges.iter().any(|e| e.vertices.contains(v)))
        .collect();
    one.vertices = ends.iter().map(|&v| whole.vertices[v].clone()).collect();
    let parts = &mut *one;
    let nets = parts.faces[0].surface.control_points.iter_mut().flatten();
    let curves = parts.edges.iter_mut().map(|e| &mut e.curve);
    for p in nets.chain(curves.flat_map(|c| &mut c.control_points)) {
        *p = moved([p[0], p[1], p[2]]).to_vec();
    }
    for e in &mut one.edges {
        e.vertices = e
            .vertices
            .map(|v| ends.iter().position(|x| *x == v).unwrap());
    }
    for v in &mut one.vertices {
        v.point = moved(v.point);
    }
    one.rebuild_topology_ids();
    one.validate().unwrap();
    one
}

/// A round lid at a height, turned about the axis and scaled.
fn lid(face: usize, z: f64, [c, s]: [f64; 2], scale: f64) -> Model {
    piece(face, |[x, y, _]| {
        [scale * (c * x - s * y), scale * (s * x + c * y), z]
    })
}

#[test]
fn round_lids_close_a_wall_with_one_seam() {
    use std::f64::consts::PI;
    // Turned, in line with the seam, almost in line with it; smaller and larger than the wall.
    let turns = [
        [0.6, 0.8],
        [1., 0.],
        [0.001f64.cos(), 0.001f64.sin()],
        [-1., 0.],
    ];
    for turn in turns {
        for scale in [1., 0.985, 1.01] {
            let parts = vec![
                piece(0, |p| p),
                lid(1, -0.02, turn, scale),
                lid(2, 2.02, [turn[0], -turn[1]], scale),
            ];
            let report = close(&Model::sheet_compound(parts).unwrap().0, 0.05);
            assert!((volume(&report) - PI * 2.04).abs() < 1e-5);
        }
    }
}

#[test]
fn a_ring_between_two_parts_of_one_tube_is_closed() {
    use std::f64::consts::PI;
    let low = piece(0, |p| p);
    let high = piece(0, |[x, y, z]| {
        [0.8 * x - 0.6 * y, 0.6 * x + 0.8 * y, z + 2.03]
    });
    let lids = [lid(1, 0., [0., 1.], 1.), lid(2, 4.03, [0.6, 0.8], 1.)];
    let parts = [vec![low, high], lids.to_vec()].concat();
    let report = close(&Model::sheet_compound(parts).unwrap().0, 0.05);
    assert!((volume(&report) - PI * 4.03).abs() < 1e-5);
}

/// The wall of a tube that goes round but for `open` radians.
fn slit_wall(open: f64, height: f64, radius: impl Fn(f64) -> f64) -> Surface {
    let turn = std::f64::consts::TAU - open;
    let half = turn / 8.;
    let row = |k: usize| -> Vec<V3> {
        let angle = open / 2. + half * k as f64;
        let r = radius(k as f64 / 8.) * if k % 2 == 1 { 1. / half.cos() } else { 1. };
        vec![
            [r * angle.cos(), r * angle.sin(), 0.],
            [r * angle.cos(), r * angle.sin(), height],
        ]
    };
    let mut wall = patch(&(0..3).map(row).collect::<Vec<_>>());
    let knot = |k: usize| k as f64 / 4.;
    wall.knots_u = [
        vec![0.; 3],
        vec![knot(1); 2],
        vec![knot(2); 2],
        vec![knot(3); 2],
        vec![1.; 3],
    ]
    .concat();
    wall.control_points = (0..9)
        .map(|k| row(k).iter().map(|p| p.to_vec()).collect())
        .collect();
    wall.weights = (0..9)
        .map(|k| vec![if k % 2 == 1 { half.cos() } else { 1. }; 2])
        .collect();
    wall
}

#[test]
fn a_rolled_wall_is_closed_along_its_own_seam() {
    use std::f64::consts::PI;
    let wall = |open| freeform::sheet(&slit_wall(open, 2., |_| 1.), 1e-6).unwrap();
    let report = close(&wall(0.03), 0.05);
    assert_eq!(
        (report.met.len(), report.sewn_edges),
        (1, 1),
        "{:?}",
        report.skipped
    );
    assert_eq!((report.model.edges.len(), report.free_edges), (3, 2));
    for turn in [[0.6, 0.8], [1., 0.], [0.001f64.cos(), 0.001f64.sin()]] {
        let lids = [lid(1, -0.02, turn, 1.), lid(2, 2.02, turn, 1.)];
        let parts = [vec![wall(0.03)], lids.to_vec()].concat();
        let report = close(&Model::sheet_compound(parts).unwrap().0, 0.05);
        assert!((volume(&report) - PI * 2.04).abs() < 1e-5);
    }
}

#[test]
fn a_notch_in_a_flat_sheet_is_no_seam() {
    // Its sides belong to one plane and lie side by side on it.
    let sheet = freeform::sheet(&flat([0.; 3], [0.04, 0., 0.], [0., 5., 0.]), 1e-6).unwrap();
    let report = close(&sheet, 0.05);
    assert_eq!((report.met.len(), report.free_edges), (0, 4));
}

#[test]
fn a_slanted_parting_line_ends_at_its_walls() {
    // The top is parted by a gap; its rim is short of the walls or lies on them.
    for (slope, rim) in [(0.3, 0.02), (1.2, 0.02), (0.8, 0.), (0., 0.)] {
        let at = |y: f64, side: f64| 5. + slope * (y - 4.) + side * 0.015;
        let [a, b] = [rim, 8. - rim];
        let quad = |p: [[f64; 2]; 4]| {
            let [p, q, r, s] = p.map(|[x, y]| [x, y, 6.]);
            patch(&[vec![p, s], vec![q, r]])
        };
        let mut surfaces = sides([10., 8., 6.], 0.);
        surfaces[1] = quad([[a, a], [at(a, -1.), a], [at(b, -1.), b], [a, b]]);
        surfaces.push(quad([
            [at(a, 1.), a],
            [10. - rim, a],
            [10. - rim, b],
            [at(b, 1.), b],
        ]));
        let report = close(&joined(&surfaces), 0.05);
        assert!((volume(&report) - 480.).abs() < 1e-6, "{slope} {rim}");
    }
}

#[test]
fn a_gap_closes_up_to_the_limit_and_not_beyond() {
    let size = [30., 20., 10.];
    // Two sides that both stop short of an edge by 0.05.
    let wide = 0.05 * 2f64.sqrt();
    let open = joined(&sides(size, 0.05));
    let below = close(&open, wide * 0.999);
    assert_eq!((below.met.len(), below.sewn_edges), (0, 0));
    assert_eq!(below.model, open);
    for limit in [wide * (1. + 1e-9), wide * 1.5] {
        let done = close(&open, limit);
        assert_eq!(done.met.len(), 12);
        assert!((volume(&done) - 6000.).abs() < 1e-6);
    }
    // Narrower than the tolerance of the model: sewn as it is.
    let near = close(&joined(&sides(size, 2e-7)), 0.1);
    assert!((volume(&near) - 6000.).abs() < 1e-3);
    // A drawing in inches keeps its proportions.
    let inch = |v: f64| v * 25.4;
    let done = close(&joined(&sides(size.map(inch), inch(0.05))), inch(0.1));
    assert!((volume(&done) / 25.4f64.powi(3) - 6000.).abs() < 1e-6);
}

#[test]
fn closing_twice_changes_nothing() {
    let once = close(&joined(&sides([30., 20., 10.], 0.05)), 0.1);
    volume(&once);
    let twice = close(&once.model, 0.1);
    assert_eq!((twice.met.len(), twice.sewn_edges), (0, 0));
    assert_eq!(twice.model, once.model);
}

#[test]
fn a_thin_wall_is_never_closed_upon_itself() {
    for thick in [0.3, 0.15, 0.08] {
        let done = close(&joined(&sides([30., 20., thick], 0.01)), 0.1);
        let faces = done.model.faces.len();
        assert_eq!(faces, 6, "{thick}: a side went");
        if done.free_edges == 0 {
            assert!((volume(&done) - 600. * thick).abs() < 1e-6, "{thick}");
        } else {
            assert!(
                !done.skipped.is_empty(),
                "{thick}: left open without a reason"
            );
        }
    }
    let done = close(&joined(&sides([30., 20., 0.3], 0.01)), 0.1);
    assert!((volume(&done) - 180.).abs() < 1e-6);
}

#[test]
fn boxes_seen_from_inside_and_a_face_turned_over() {
    let near = sides([10., 8., 6.], 0.05);
    let far = near.iter().map(|side| {
        let mut side = side.clone();
        for p in side.control_points.iter_mut().flatten() {
            p[0] += 40.;
        }
        side
    });
    let mut source = joined(&near.iter().cloned().chain(far).collect::<Vec<_>>());
    for face in source.shells.iter_mut().flat_map(|s| &mut s.faces) {
        face.reversed = !face.reversed;
    }
    let report = close(&source, 0.2);
    assert_eq!(report.not_solid, None);
    assert_eq!(report.model.bodies.len(), 2);
    let mass = brep_core::analysis::mass_properties(&report.model, 1e-6, 500_000).unwrap();
    assert!((mass.signed_volume_mm3 - 960.).abs() < 1e-8);
    // One face against the others leaves the box open, and the reason is told.
    let mut source = joined(&near);
    let face = &mut source.shells[1].faces[0];
    face.reversed = !face.reversed;
    let report = close(&source, 0.2);
    assert!(report.free_edges > 0);
    assert!(report.not_solid.unwrap().contains("opposite sides"));
}

#[test]
fn a_lid_that_hangs_through_the_floor_makes_no_solid() {
    let sagging = |depth: f64| {
        let mut surfaces = sides([10., 8., 6.], 0.);
        let mut lid = vec![vec![[0.; 3]; 3]; 3];
        for (i, row) in lid.iter_mut().enumerate() {
            for (j, p) in row.iter_mut().enumerate() {
                *p = [5. * i as f64, 4. * j as f64, 6.];
            }
        }
        // The middle pole weighs a quarter in the middle.
        lid[1][1][2] -= 4. * depth;
        surfaces[1] = patch(&lid);
        close(&joined(&surfaces), 0.01)
    };
    // Each pole of a biquadratic patch holds a ninth of the volume under it.
    let expected = 480. - 80. * 4. * 5. / 9.;
    assert!((volume(&sagging(5.)) - expected).abs() < 1e-6);
    let through = sagging(8.);
    assert!(through.model.bodies.is_empty());
    let reason = through.not_solid.unwrap();
    assert!(reason.contains("go through each other"), "{reason}");
}
