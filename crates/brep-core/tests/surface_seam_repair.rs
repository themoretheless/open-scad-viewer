#![cfg(feature = "codec")]
use brep_core::{
    Model,
    defects::DefectBudget,
    healing::{
        SurfaceExtensionBudget, extend_surface_seams,
        surface_extension::{EXTEND_BUDGET_EXCEEDED, EXTEND_CAP_EXCEEDED},
    },
    retained_uv_boolean::build_uv_region_sheet,
    same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
};
use nurbs_core::surface::Surface;

fn sheet(s: &Surface) -> Model {
    build_uv_region_sheet(
        s,
        &[UvRegion {
            outer: vec![[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
            holes: vec![],
        }],
        false,
        1e-7,
        SameSurfaceUvLimits::default(),
    )
    .unwrap()
}

fn budget(cap: f64) -> SurfaceExtensionBudget {
    SurfaceExtensionBudget {
        defects: DefectBudget::default(),
        sewing_tolerance_mm: cap,
        extension_cap_mm: cap,
        max_candidates: 8,
        samples_per_use: 17,
    }
}

fn graph() -> Surface {
    let mut s = nurbs_core::patches::plane([0.; 3], [1., 0., 0.], [0., 1., 0.]).unwrap();
    s.control_points[1][1] = vec![3., 1., 1.];
    s
}

#[test]
fn seam_limit_covers_the_fast_edge_and_not_just_the_middle_isocurve() {
    let full = graph();
    let mut source = sheet(&full);
    source.faces[0].surface = full.trim([0., 1. - 1e-7, 0., 1.]).unwrap();
    let original = source.clone();
    let err = extend_surface_seams(&source, budget(2.3e-7)).unwrap_err();
    assert_eq!(err.code, EXTEND_CAP_EXCEEDED);
    assert_eq!(source, original);
    let run = extend_surface_seams(&source, budget(4e-7)).unwrap();
    assert_eq!(run.report.conversions.len(), 1);
    assert!(run.report.gaps.before_mm > 3e-7);
    assert!(run.report.gaps.after_mm < 1e-12);
    assert_eq!(run.model.edges, source.edges);
    assert_eq!(run.model.loops, source.loops);
    assert_eq!(run.model.vertices, source.vertices);
    assert_eq!(run.model.1, source.1);
    run.model.validate_continuous(100_000).unwrap();
    let again = extend_surface_seams(&run.model, budget(4e-7)).unwrap();
    assert_eq!(again.model, run.model);
    assert!(again.report.conversions.is_empty());
}

#[test]
fn simultaneous_corner_gaps_use_one_atomic_budget() {
    let full = graph();
    let mut source = sheet(&full);
    source.faces[0].surface = full.trim([1e-7, 1. - 1e-7, 0., 1. - 1e-7]).unwrap();
    let original = source.clone();
    let mut options = budget(1e-6);
    options.max_candidates = 2;
    assert_eq!(
        extend_surface_seams(&source, options).unwrap_err().code,
        EXTEND_BUDGET_EXCEEDED
    );
    assert_eq!(
        extend_surface_seams(&source, budget(4e-7))
            .unwrap_err()
            .code,
        EXTEND_CAP_EXCEEDED
    );
    assert_eq!(source, original);
    let run = extend_surface_seams(&source, budget(1e-6)).unwrap();
    assert_eq!(run.report.conversions.len(), 1);
    assert!(run.report.gaps.after_mm < 1e-12);
    run.model.validate_continuous(100_000).unwrap();
    let restored = &run.model.faces[0].surface;
    for i in 0..=12 {
        for j in 0..=12 {
            let u = f64::from(i) / 12.;
            let v = f64::from(j) / 12.;
            let p = full.evaluate(u, v).unwrap().point;
            let q = restored.evaluate(u, v).unwrap().point;
            assert!(p.into_iter().zip(q).all(|(x, y)| (x - y).abs() < 1e-12));
        }
    }
}

#[test]
fn rational_quarter_cylinder_repair_preserves_the_radius_and_edge_clocks() {
    let arc = nurbs_core::primitives::circle_arc([0.; 3], [0., 0., 1.], 2., 0., 90.).unwrap();
    let full = nurbs_core::surface::extrude(&arc, [0., 0., 3.]).unwrap();
    let mut source = sheet(&full);
    for trim in [[0., 1., 0., 1. - 1e-7], [0., 1. - 1e-7, 0., 1.]] {
        source.faces[0].surface = full.trim(trim).unwrap();
        let run = extend_surface_seams(&source, budget(1e-6)).unwrap();
        run.model.validate_continuous(100_000).unwrap();
        assert_eq!(run.model.loops, source.loops);
        let s = &run.model.faces[0].surface;
        for u in [0., 0.25, 0.5, 0.75, 1.] {
            let p = s.evaluate(u, 1.).unwrap().point;
            assert!((p[0].hypot(p[1]) - 2.).abs() < 1e-11);
            assert!((p[2] - 3.).abs() < 1e-11);
        }
    }
}

#[test]
fn exhausted_agreement_budget_cannot_publish_a_clean_no_op() {
    let source = sheet(&graph());
    let mut options = budget(1e-6);
    options.defects.max_cells = 1;
    assert_eq!(
        extend_surface_seams(&source, options).unwrap_err().code,
        EXTEND_BUDGET_EXCEEDED
    );
}
