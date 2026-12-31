//! Curved faces moved along their normals or by a vector, checked by volume.
use brep_core::analytic_features::{EdgeFinish, finish_edge};
use brep_core::direct_edit::{FaceShift, ShiftFacesReport, replace_face, shift_faces};
use brep_core::{Model, boolean, cuboid, cylinder, frustum, sphere, torus, transform, tube};
use nurbs_core::foundation::guards::Budget;
use std::f64::consts::PI;

fn shift(model: &Model, face: usize, by: FaceShift) -> ShiftFacesReport {
    let budget = Budget::new(20_000_000, 8, 120_000).unwrap();
    shift_faces(model, &[face], by, &budget).unwrap()
}

fn check(report: &ShiftFacesReport, volume: f64) {
    report.model.validate().unwrap();
    let error = (report.volume_after_mm3 - volume).abs() / volume;
    assert!(
        error < 1e-7,
        "{} instead of {volume}",
        report.volume_after_mm3
    );
    let most = |n: usize, m: usize| n.max(m);
    let largest = (report.model.edges.iter())
        .map(|e| e.curve.control_points.len())
        .fold(0, most);
    assert!(largest < 80, "{largest}");
}

fn curved(model: &Model) -> usize {
    let bent = |f: &brep_core::Face| f.surface.degree_u.max(f.surface.degree_v) > 1;
    model.faces.iter().position(bent).unwrap()
}

#[test]
fn whole_round_bodies() {
    let ball = sphere(5.).unwrap();
    for d in [1., -2.] {
        check(
            &shift(&ball, 0, FaceShift::Normal(d)),
            4. / 3. * PI * (5f64 + d).powi(3),
        );
    }
    let ring = torus(10., 3.).unwrap();
    for d in [1.5, -1.] {
        check(
            &shift(&ring, 0, FaceShift::Normal(d)),
            2. * PI * PI * 10. * (3f64 + d).powi(2),
        );
    }
}

#[test]
fn walls_between_caps() {
    let round = cylinder(5., 10.).unwrap();
    for d in [1.25, -2.] {
        let report = shift(&round, curved(&round), FaceShift::Normal(d));
        check(&report, PI * (5f64 + d).powi(2) * 10.);
        assert_eq!(report.kind, "cylinder");
        assert_eq!(report.model.faces.len(), round.faces.len());
    }
    let cone = frustum(5., 3., 10.).unwrap();
    let slant = (104f64).sqrt() / 10.;
    for d in [1., -1.5] {
        let report = shift(&cone, curved(&cone), FaceShift::Normal(d));
        let (a, b) = (5. + d * slant, 3. + d * slant);
        check(&report, PI * 10. / 3. * (a * a + a * b + b * b));
        assert_eq!(report.kind, "cone");
    }
}

#[test]
fn one_wall_of_a_tube_and_a_moved_bore() {
    let pipe = tube(5., 3., 10.).unwrap();
    let mut areas = Vec::new();
    for face in 0..pipe.faces.len() {
        let surface = &pipe.faces[face].surface;
        if surface.degree_u.max(surface.degree_v) < 2 {
            continue;
        }
        let report = shift(&pipe, face, FaceShift::Normal(0.5));
        areas.push(report.volume_after_mm3 / PI / 10.);
        if (areas[areas.len() - 1] - (25. - 6.25)).abs() < 1e-5 {
            let by = FaceShift::Vector([1., 0.5, 0.]);
            check(&shift(&pipe, face, by), 160. * PI);
        }
    }
    let near = |x: f64| areas.iter().any(|a| (a - x).abs() < 1e-5);
    assert!(
        near(5.5f64.powi(2) - 9.) && near(25. - 2.5f64.powi(2)),
        "{areas:?}"
    );
}

fn at_height(model: &Model, edge: &brep_core::Edge, z: f64) -> bool {
    let level = |&v: &usize| (model.vertices[v].point[2] - z).abs() < 1e-9;
    edge.vertices.iter().all(level)
}

/// Everything a rounding joins moves together, and its radius grows.
#[test]
fn rounded_edges_go_with_their_faces() {
    let block = cuboid([0.; 3], [10., 8., 6.]).unwrap();
    let upright = (block.edges.iter())
        .position(|e| {
            let [a, b] = e.vertices.map(|v| block.vertices[v].point);
            a[2] != b[2] && a[0] == 10. && a[1] == 8.
        })
        .unwrap();
    let round = finish_edge(&block, upright, EdgeFinish::Round { radius_mm: 2. })
        .unwrap()
        .0;
    for d in [1., -1.] {
        let report = shift(&round, curved(&round), FaceShift::Normal(d));
        assert_eq!(report.moved_faces.len(), 3);
        let corner = (2f64 + d).powi(2) * (1. - PI / 4.);
        check(&report, 6. * ((10. + d) * (8. + d) - corner));
    }
}

/// A ring of faces that starts and ends at a sharp edge: the edge goes to the
/// place where the moved faces cross.
#[test]
fn a_sharp_edge_between_moved_faces() {
    let mut block = cuboid([0.; 3], [10., 8., 6.]).unwrap();
    for (x, y) in [(10., 8.), (0., 8.), (10., 0.)] {
        let upright = (block.edges.iter())
            .position(|e| {
                let [a, b] = e.vertices.map(|v| block.vertices[v].point);
                a[2] != b[2] && a[0] == x && a[1] == y
            })
            .unwrap();
        let finish = EdgeFinish::Round { radius_mm: 2. };
        block = finish_edge(&block, upright, finish).unwrap().0;
    }
    for d in [1., -1.] {
        let report = shift(&block, curved(&block), FaceShift::Normal(d));
        assert_eq!(report.moved_faces.len(), 7);
        let corner = (2f64 + d).powi(2) * (1. - PI / 4.);
        check(&report, 6. * ((10. + 2. * d) * (8. + 2. * d) - 3. * corner));
    }
}

/// `z = 10 + bend·(x² + y²)`.
fn bowl(bend: f64, half: f64) -> nurbs_core::surface::Surface {
    let square = [half * half, -half * half, half * half];
    let place = |i: usize| half * (i as f64 - 1.);
    let row = |i: usize| {
        (0..3)
            .map(|j| vec![place(i), place(j), 10. + bend * (square[i] + square[j])])
            .collect()
    };
    nurbs_core::surface::Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: (0..3).map(row).collect(),
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    }
}

#[test]
fn a_free_form_cap() {
    let post = cylinder(5., 10.).unwrap();
    let flat = |f: &brep_core::Face| {
        let wire = &post.loops[f.outer].coedges;
        wire.iter()
            .all(|c| at_height(&post, &post.edges[c.edge], 10.))
    };
    let top = post.faces.iter().position(flat).unwrap();
    let budget = Budget::new(20_000_000, 8, 120_000).unwrap();
    let bend = 0.03;
    let model = replace_face(&post, top, &bowl(bend, 9.), &budget)
        .unwrap()
        .model;
    for d in [1f64, -2.] {
        // The parallel curve of a parabola, turned about the axis.
        let place = |r: f64| {
            let slope = 2. * bend * r;
            let long = slope.hypot(1.);
            (r - d * slope / long, 10. + bend * r * r + d / long)
        };
        let n = 200_000;
        let (mut volume, mut last) = (0., place(0.));
        for i in 1..=2 * n {
            let next = place(10. * f64::from(i) / f64::from(2 * n));
            let (a, b) = (last.0.min(5.), next.0.min(5.));
            volume += PI * (b * b - a * a) * last.1.midpoint(next.1);
            last = next;
        }
        let report = shift(&model, top, FaceShift::Normal(d));
        let error = (report.volume_after_mm3 - volume).abs() / volume;
        assert!(
            error < 1e-6,
            "{} instead of {volume}",
            report.volume_after_mm3
        );
        assert!(report.max_deviation_mm <= 4. * model.tolerance_mm);
    }
    // The radius of curvature at the bottom is 1/(2·bend).
    let refused = shift_faces(&model, &[top], FaceShift::Normal(17.), &budget);
    assert!(refused.unwrap_err().message.contains("folds"));
}

#[test]
fn a_leaning_wall() {
    let cone = frustum(5., 3., 10.).unwrap();
    let axis = brep_core::analysis::surface_classify::Axis {
        point: [0., 0., 0.],
        direction: [0., 1., 0.],
    };
    let report = shift(&cone, curved(&cone), FaceShift::Turn(axis, 0.05));
    report.model.validate().unwrap();
    assert!((report.volume_after_mm3 / report.volume_before_mm3 - 1.).abs() < 0.02);
}

/// A wall that would become as thin as a line is no wall.
#[test]
fn a_bore_keeps_off_the_sides_and_other_bores() {
    let placed = |radius: f64, x: f64| {
        let row = |k: usize| std::array::from_fn(|i| [f64::from(i == k), [x, 25., -10.][k]][i / 3]);
        let bore = cylinder(radius, 32.).unwrap();
        transform::affine(&bore, [row(0), row(1), row(2), [0., 0., 0., 1.]]).unwrap()
    };
    let plate = cuboid([0.; 3], [80., 50., 12.]).unwrap();
    let one = boolean(&plate, &placed(5., 20.), "difference").unwrap();
    let two = boolean(&one, &placed(4., 40.), "difference").unwrap();
    let budget = Budget::new(20_000_000, 8, 120_000).unwrap();
    let wall = |model: &Model, x: f64| {
        (model.faces.iter())
            .position(|f| {
                let net = f.surface.control_points.iter().flatten();
                let ends = net.fold([f64::MAX, f64::MIN], |[a, b], p| [a.min(p[0]), b.max(p[0])]);
                f.surface.degree_u.max(f.surface.degree_v) > 1 && ends[0] < x && ends[1] > x - 1e-9
            })
            .unwrap()
    };
    let moved = |model: &Model, face: usize, by: f64| {
        shift_faces(model, &[face], FaceShift::Vector([by, 0., 0.]), &budget)
    };
    for (by, free) in [(-14.9, true), (-15., false), (-17., false), (5., true)] {
        assert_eq!(moved(&one, wall(&one, 20.), by).is_ok(), free, "{by}");
    }
    for (by, free) in [(10.9, true), (11., false), (13., false)] {
        assert_eq!(moved(&two, wall(&two, 20.), by).is_ok(), free, "{by}");
    }
}
