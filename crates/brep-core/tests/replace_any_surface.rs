//! A face put on a surface its neighbours were not made for: every new edge is
//! a section of two carriers, and the volume says whether it is the right one.
use brep_core::direct_edit::{
    REPLACE_OUT_OF_DOMAIN, ReplaceFaceReport, replace_face, snap_face_to_analytic,
};
use brep_core::{Model, cuboid, cylinder, frustum, tube};
use nurbs_core::foundation::guards::Budget;
use nurbs_core::surface::Surface;
use std::f64::consts::PI;

fn put(model: &Model, face: usize, target: &Surface) -> ReplaceFaceReport {
    let budget = Budget::new(20_000_000, 8, 120_000).unwrap();
    replace_face(model, face, target, &budget).unwrap()
}

/// The face with all its corners at the given height.
fn at_height(model: &Model, z: f64) -> usize {
    let level = |f: &brep_core::Face| {
        std::iter::once(&f.outer)
            .chain(&f.holes)
            .flat_map(|&w| &model.loops[w].coedges)
            .all(|c| {
                let ends = model.edges[c.edge].vertices;
                ends.iter()
                    .all(|&v| (model.vertices[v].point[2] - z).abs() < 1e-9)
            })
    };
    model.faces.iter().position(level).unwrap()
}

/// `z = level + slope·x + bend·(x² + y²)` over a square of half-width `half`.
fn graph(level: f64, slope: f64, bend: f64, half: f64) -> Surface {
    // Bézier coefficients of t² on [-half, half] are half²·(1, -1, 1).
    let square = [half * half, -half * half, half * half];
    let place = |i: usize| half * (i as f64 - 1.);
    let height = |i, j| level + slope * place(i) + bend * (square[i] + square[j]);
    let row = |i| {
        (0..3)
            .map(|j| vec![place(i), place(j), height(i, j)])
            .collect()
    };
    Surface {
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

fn plane(level: f64, slope: f64, half: f64) -> Surface {
    let corner = |x: f64, y: f64| [x, y, level + slope * x];
    let sides = [[2. * half, 0., 2. * half * slope], [0., 2. * half, 0.]];
    nurbs_core::patches::plane(corner(-half, -half), sides[0], sides[1]).unwrap()
}

fn check(report: &ReplaceFaceReport, volume: f64) {
    let model = &report.model;
    model.validate().unwrap();
    let error = (report.volume_after_mm3 - volume).abs() / volume;
    assert!(
        error < 1e-7,
        "volume {} instead of {volume}",
        report.volume_after_mm3
    );
    assert!(report.max_surface_residual_mm <= model.tolerance_mm * 8.);
    let sizes: Vec<_> = model
        .edges
        .iter()
        .map(|e| (e.curve.degree, e.curve.control_points.len()))
        .collect();
    assert!(sizes.iter().all(|&(_, n)| n < 80), "{sizes:?}");
}

#[test]
fn slanted_cap_of_a_cylinder_is_an_exact_ellipse() {
    let model = cylinder(5., 10.).unwrap();
    let top = at_height(&model, 10.);
    for (level, slope) in [(10., 0.3), (12., 0.3), (7., -0.8), (8., 0.)] {
        let report = put(&model, top, &plane(level, slope, 9.));
        check(&report, 25. * PI * level);
        assert_eq!(report.target_kind, "plane");
        let rim = report.model.faces[top].outer;
        let conic = |e: usize| report.model.edges[e].curve.degree == 2;
        assert!(
            report.model.loops[rim]
                .coedges
                .iter()
                .all(|c| conic(c.edge))
        );
    }
}

#[test]
fn slanted_cap_of_a_cone_and_of_a_tube() {
    let model = frustum(5., 3., 10.).unwrap();
    let (tan, slope, below) = (0.2f64, 0.25f64, 25. - 9.5f64);
    let tip = PI * tan * tan * below.powi(3) / 3. / (1. - (tan * slope).powi(2)).powf(1.5);
    let report = put(&model, at_height(&model, 10.), &plane(9.5, slope, 9.));
    check(&report, 25. * PI * 25. / 3. - tip);

    let model = tube(5., 3., 10.).unwrap();
    let report = put(&model, at_height(&model, 10.), &plane(11., 0.4, 9.));
    check(&report, 16. * PI * 11.);
}

#[test]
fn curved_caps() {
    let disc = |r: f64, level: f64, bend: f64| PI * r * r * level + bend * PI * r.powi(4) / 2.;
    let model = cylinder(5., 10.).unwrap();
    for bend in [0.03, -0.05] {
        let report = put(&model, at_height(&model, 10.), &graph(10., 0.1, bend, 9.));
        check(&report, disc(5., 10., bend));
        assert_eq!(report.target_kind, "surface");
    }
    let model = tube(5., 3., 10.).unwrap();
    let report = put(&model, at_height(&model, 10.), &graph(10., 0., 0.02, 9.));
    check(&report, disc(5., 10., 0.02) - disc(3., 10., 0.02));

    let model = cuboid([0.; 3], [4., 6., 10.]).unwrap();
    let report = put(&model, at_height(&model, 10.), &graph(10., 0.1, 0.02, 9.));
    let square = (4f64.powi(3) * 6. + 6f64.powi(3) * 4.) / 3.;
    check(&report, 240. + 0.1 * 8. * 6. + 0.02 * square);
}

#[test]
fn box_under_a_leaning_cylinder() {
    let (radius, lean) = (20f64, 0.2f64);
    let (sin, cos) = lean.sin_cos();
    let mut target = nurbs_core::primitives::cylinder([0.; 3], radius, 80.).unwrap();
    for p in target.control_points.iter_mut().flatten() {
        // The axis along (cos, 0, sin) through (-30·cos, 5, -10 - 30·sin).
        let along = p[2] - 30.;
        *p = vec![
            along * cos - p[0] * sin,
            5. + p[1],
            -10. + along * sin + p[0] * cos,
        ];
    }
    let model = cuboid([0.; 3], [10., 10., 10.]).unwrap();
    let report = put(&model, at_height(&model, 10.), &target);
    let n = 400;
    let middle = |i: usize| (i as f64 + 0.5) * 10. / n as f64;
    let height =
        |x: f64, y: f64| ((radius * radius - (y - 5.).powi(2)).sqrt() + x * sin) / cos - 10.;
    let sum: f64 = (0..n)
        .flat_map(|i| (0..n).map(move |j| height(middle(i), middle(j))))
        .sum();
    let volume = sum * (10. / n as f64).powi(2);
    assert!((report.volume_after_mm3 - volume).abs() < 1e-5 * volume);
    assert_eq!(report.target_kind, "cylinder");
}

#[test]
fn neighbours_are_continued_and_small_targets_refused() {
    let model = cuboid([0.; 3], [10., 10., 10.]).unwrap();
    let top = at_height(&model, 10.);
    check(&put(&model, top, &plane(11., 0.1, 20.)), 1100. + 0.1 * 500.);
    let budget = Budget::new(20_000_000, 8, 120_000).unwrap();
    let error = replace_face(&model, top, &plane(11., 0., 9.), &budget).unwrap_err();
    assert_eq!(error.code, REPLACE_OUT_OF_DOMAIN);
}

#[test]
fn a_nearly_flat_ring_becomes_flat() {
    let half = 5.5;
    let model = tube(5., 3., 10.).unwrap();
    let top = at_height(&model, 10.);
    let mut model = put(&model, top, &plane(10., 0., half)).model;
    // 1e-7·(r² - 25)·(r² - 9): flat on both circles and nowhere else.
    let (one, two) = ([1., 0., -1. / 3., 0., 1.], [1., -1., 1., -1., 1.]);
    let square = |i: usize| one[i] * half * half;
    let fourth = |i: usize| two[i] * half.powi(4);
    let height = |i: usize, j: usize| {
        let r2 = square(i) + square(j);
        10. + 1e-7 * (fourth(i) + 2. * square(i) * square(j) + fourth(j) - 34. * r2 + 225.)
    };
    let place = |i: usize| half * (i as f64 / 2. - 1.);
    let row = |i| {
        (0..5)
            .map(|j| vec![place(i), place(j), height(i, j)])
            .collect()
    };
    model.faces[top].surface = Surface {
        degree_u: 4,
        degree_v: 4,
        knots_u: [[0.; 5], [1.; 5]].concat(),
        knots_v: [[0.; 5], [1.; 5]].concat(),
        control_points: (0..5).map(row).collect(),
        weights: vec![vec![1.; 5]; 5],
        periodic_u: false,
        periodic_v: false,
    };
    model.validate().unwrap();
    let budget = Budget::new(20_000_000, 8, 120_000).unwrap();
    let report = snap_face_to_analytic(&model, top, 1e-3, &budget).unwrap();
    assert_eq!(report.target_kind, "plane");
    assert!(report.max_deviation_mm > 1e-6);
    assert_eq!(report.model.edges, model.edges);
    let volume = brep_core::analysis::mass_properties(&report.model, 1e-6, 500_000).unwrap();
    assert!((volume.signed_volume_mm3 - 160. * PI).abs() < 1e-6);
}

/// Acceptance on the sun gear of the planetary spinner: 32 helical teeth and
/// a bore, every wall ends on the replaced face.
#[test]
fn the_end_of_the_spinner_gear() {
    let spec = brep_core::GearSpec {
        module: 1.5,
        teeth: 32,
        height: 10.,
        helix_angle_deg: -35.,
        herringbone: true,
        clearance: 0.1,
        backlash: 0.05,
        bore: 42.,
        ..Default::default()
    };
    let gear = brep_core::gear(&spec).unwrap();
    let height = |i: usize| gear.vertices[i].point[2];
    let end = (0..gear.vertices.len())
        .map(height)
        .fold(f64::MIN, f64::max);
    let top = at_height(&gear, end);
    let bottom = (0..gear.vertices.len())
        .map(height)
        .fold(f64::MAX, f64::min);
    let whole = end - bottom;
    let level = end - 0.5;
    let report = put(&gear, top, &graph(level, 0.01, 1e-4, 40.));
    assert_eq!(report.model.faces.len(), gear.faces.len());
    let share = report.volume_after_mm3 / report.volume_before_mm3;
    // A slope adds nothing to first order, a bend about 1e-4·r²/2.
    assert!((share - (whole - 0.5) / whole).abs() < 0.01, "{share}");
}
