//! One tolerance budget through sewing, Booleans, scaling and later edits.
use brep_core::defects::DefectBudget;
use brep_core::healing::tolerant_sew::{CertifiedSewingRun, SewingBudget};
use brep_core::healing_report::HealingStatus;
use brep_core::operation_contracts::{TOLERANCE_GROWTH_LIMIT, contracted_sew};
use brep_core::transform::affine;
use brep_core::{Model, boolean, cuboid};

fn cube(size: f64) -> Model {
    cuboid([0.; 3], [size; 3]).unwrap()
}

fn with_gap(mut model: Model, gap: f64) -> Model {
    let vertex = model.edges[0].vertices[0];
    model.vertices[vertex].point[0] += gap;
    model
}

fn sew(model: &Model, cumulative_cap_mm: f64) -> Result<CertifiedSewingRun, nurbs_core::Error> {
    contracted_sew(
        model,
        SewingBudget {
            defects: DefectBudget::default(),
            user_cap_mm: 1.,
            cumulative_cap_mm,
            max_candidates: 64,
        },
    )
}

fn scale(factors: [f64; 3]) -> [[f64; 4]; 4] {
    let mut matrix = [[0.; 4]; 4];
    for (i, factor) in factors.into_iter().enumerate() {
        matrix[i][i] = factor;
    }
    matrix[3][3] = 1.;
    matrix
}

/// A valid body whose first edge really leaves the exact line by `deviation`.
fn bent(tolerance: f64, deviation: f64) -> Model {
    let mut model = cube(10.);
    model.tolerance_mm = tolerance;
    let mut curve = model.edges[0].curve.elevate(2).unwrap();
    for value in &mut curve.control_points[1] {
        *value -= deviation;
    }
    model.edges[0].curve = curve;
    model.validate().unwrap();
    model
}

#[test]
fn local_tolerances_survive_the_repair_of_their_entities() {
    let mut model = cube(10.);
    let vertex = model.edges[0].vertices[0];
    let (edge_id, vertex_id) = (model.1.edges[0], model.1.vertices[vertex]);
    model.1.local_tolerances_mm.insert(edge_id, 1e-5);
    // The other edges of this vertex get the same gap, so one loose edge is
    // not enough: the vertex itself has to admit it.
    let error = sew(&with_gap(model.clone(), 5e-5), 10.).unwrap_err();
    assert_eq!(error.code, "BREP_SEW_GAP_EXCEEDS_TOLERANCE");
    model.1.local_tolerances_mm.insert(vertex_id, 1e-5);
    let run = sew(&with_gap(model, 5e-5), 10.).unwrap();
    let sewn = run.run.model;
    assert_eq!(run.run.report.status, HealingStatus::Complete);
    assert!((sewn.tolerance_mm - 5e-5).abs() < 1e-12);
    assert_eq!(sewn.1.local_tolerances_mm.len(), 2);
    assert_eq!(sewn.1.local_tolerances_mm[&sewn.1.edges[0]], 1e-5);
    assert_eq!(sewn.1.local_tolerances_mm[&sewn.1.vertices[vertex]], 1e-5);
    sewn.validate().unwrap();
}

#[test]
fn a_loose_edge_elsewhere_does_not_admit_a_gap() {
    let mut model = cube(10.);
    let vertex = model.edges[0].vertices[0];
    let far = (0..model.edges.len())
        .find(|&edge| {
            model.edges[edge].vertices.iter().all(|&end| {
                !model
                    .edges
                    .iter()
                    .any(|e| e.vertices.contains(&vertex) && e.vertices.contains(&end))
            })
        })
        .unwrap();
    let far = model.1.edges[far];
    model.1.local_tolerances_mm.insert(far, 1e-4);
    let error = sew(&with_gap(model, 5e-5), 10.).unwrap_err();
    assert_eq!(error.code, "BREP_SEW_GAP_EXCEEDS_TOLERANCE");
}

#[test]
fn a_large_body_sews_at_the_tolerance_of_its_scale() {
    // The scene level is 1e-9 of the diagonal: about 1.7e-4 mm here.
    let run = sew(&with_gap(cube(1e5), 1e-4), 10.).unwrap();
    assert_eq!(run.run.report.status, HealingStatus::Complete);
    assert!((run.run.model.tolerance_mm - 1e-4).abs() < 1e-10);
    // The same gap in a small body is a hundred times too large.
    let error = sew(&with_gap(cube(10.), 1e-4), 10.).unwrap_err();
    assert_eq!(error.code, "BREP_SEW_GAP_EXCEEDS_TOLERANCE");
}

#[test]
fn a_rolled_back_run_returns_its_report_and_the_input() {
    let model = with_gap(cube(10.), 3e-7);
    let run = sew(&model, 1e-7).unwrap();
    assert_eq!(run.run.report.status, HealingStatus::RolledBack);
    assert!(run.tolerance_handoff.is_none());
    assert_eq!(run.run.model, model);
    assert!(!run.run.report.refusal_reasons.is_empty());
}

#[test]
fn sewn_body_goes_through_scale_boolean_and_scale() {
    let start = cube(10.);
    let sewn = sew(&with_gap(start.clone(), 5e-7), 10.).unwrap().run.model;
    let inches = affine(&sewn, scale([25.4; 3])).unwrap();
    let tool = cuboid([100., 100., -10.], [150., 150., 300.]).unwrap();
    let cut = boolean(&inches, &tool, "difference").unwrap();
    // No step tightens the budget and nothing here needs a looser one.
    assert_eq!(cut.tolerance_mm, sewn.tolerance_mm);
    assert!(cut.tolerance_mm <= start.tolerance_mm * TOLERANCE_GROWTH_LIMIT);
    let back = affine(&cut, scale([1. / 25.4; 3])).unwrap();
    let volume = brep_core::analysis::mass_properties(&back, 1e-6, 200_000)
        .unwrap()
        .signed_volume_mm3;
    let hole = (50_f64 / 25.4).powi(2) * 10.;
    assert!((volume - (1000. - hole)).abs() < 1e-3, "{volume}");
}

#[test]
fn scaling_grows_the_tolerance_a_body_uses() {
    let body = bent(1e-7, 0.9e-7);
    assert_eq!(affine(&body, scale([0.1; 3])).unwrap().tolerance_mm, 1e-7);
    let grown = affine(&body, scale([25.4; 3])).unwrap();
    assert!((grown.tolerance_mm - 25.4e-7).abs() < 1e-18);
    // Only the largest stretch counts.
    let long = affine(&body, scale([2., 25.4, 1.])).unwrap();
    assert!((long.tolerance_mm - 25.4e-7).abs() < 1e-18);
    // An accurate body keeps its tolerance at any scale.
    assert_eq!(affine(&cube(10.), scale([1e3; 3])).unwrap().tolerance_mm, 1e-7);
}

#[test]
fn a_rotation_keeps_every_tolerance() {
    let mut body = bent(1e-7, 0.9e-7);
    let edge = body.1.edges[3];
    body.1.local_tolerances_mm.insert(edge, 1e-5);
    let (sin, cos) = 0.7_f64.sin_cos();
    let turn = [
        [cos, -sin, 0., 5.],
        [sin, cos, 0., -3.],
        [0., 0., 1., 2.],
        [0., 0., 0., 1.],
    ];
    let turned = affine(&body, turn).unwrap();
    assert_eq!(turned.tolerance_mm, 1e-7);
    assert_eq!(turned.1.local_tolerances_mm[&edge], 1e-5);
    let larger = affine(&body, scale([3.; 3])).unwrap();
    assert!((larger.1.local_tolerances_mm[&edge] - 3e-5).abs() < 1e-18);
}

#[test]
fn scaling_past_the_loosest_tolerance_is_refused_by_name() {
    let error = affine(&bent(1e-3, 5e-4), scale([1e3; 3])).unwrap_err();
    assert_eq!(error.code, "BREP_TOLERANCE_CONTRACT_REFUSED");
    assert!(error.message.contains("Scaling"), "{}", error.message);
}
