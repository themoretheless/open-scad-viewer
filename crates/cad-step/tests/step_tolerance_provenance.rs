//! T01.1 acceptance: one shape in mm, m and inches coincides in millimetres
//! within the declared uncertainty, the provenance of the tolerance is
//! reported, and a conflicting unit context is refused before any model exists.
use brep_core::cuboid;
use cad_step::{StepLengthUnit as Unit, export_step_v9_in_units, import_step_geometry, import_step_v9};

fn solid() -> brep_core::Model {
    let mut model = cuboid([-25.4, 10., 20.], [25.4, 12., 24.]).unwrap();
    model.tolerance_mm = 0.002;
    model
}

#[test]
fn declared_uncertainty_and_scale_survive_every_length_unit() {
    let model = solid();
    for (unit, expected_scale) in [
        (Unit::Millimetre, 1.0),
        (Unit::Metre, 1000.0),
        (Unit::Inch, 25.4),
    ] {
        let (text, _, _) = export_step_v9_in_units(&model, unit, false).unwrap();
        let (restored, _, report) = import_step_v9(&text).unwrap();
        assert!(
            (restored.tolerance_mm - 0.002).abs() <= 1e-12,
            "{unit:?}: restored tolerance {}",
            restored.tolerance_mm
        );
        assert_eq!(report.tolerance.source, "declared_uncertainty");
        assert!(
            (report.tolerance.declared_uncertainty_mm.unwrap() - 0.002).abs() <= 1e-12,
            "{unit:?}: declared uncertainty {:?}",
            report.tolerance.declared_uncertainty_mm
        );
        assert!(
            (report.tolerance.length_scale_to_mm.unwrap() - expected_scale).abs()
                <= expected_scale * 1e-12,
            "{unit:?}: scale {:?}",
            report.tolerance.length_scale_to_mm
        );
        assert_eq!(report.tolerance.tolerance_mm, restored.tolerance_mm);
        assert_eq!(restored.faces.len(), model.faces.len());
        assert_eq!(restored.vertices.len(), model.vertices.len());
        for (left, right) in model.vertices.iter().zip(&restored.vertices) {
            for axis in 0..3 {
                assert!(
                    (left.point[axis] - right.point[axis]).abs() <= 1e-9,
                    "{unit:?}: vertex {axis} moved from {} to {}",
                    left.point[axis],
                    right.point[axis]
                );
            }
        }
    }
}

#[test]
fn conflicting_length_units_are_refused_before_geometry() {
    const TEXT: &str = include_str!("fixtures/bounded-surface-ap242.step");
    let conflicting = TEXT
        .replace(
            "GLOBAL_UNIT_ASSIGNED_CONTEXT((#34))",
            "GLOBAL_UNIT_ASSIGNED_CONTEXT((#34,#9001))",
        )
        .replace(
            "ENDSEC;\nEND-ISO-10303-21;",
            "#9001=SI_UNIT($,.METRE.);\nENDSEC;\nEND-ISO-10303-21;",
        );
    assert_ne!(conflicting, TEXT);
    let error = import_step_v9(&conflicting).unwrap_err();
    assert!(
        error.message.contains("conflicting STEP length units"),
        "unexpected error: {}",
        error.message
    );
}

#[test]
fn geometry_route_reports_declared_uncertainty_without_ap242_only_pmi() {
    const TEXT: &str = include_str!("fixtures/bounded-surface-ap242.step");
    let imported = import_step_geometry(TEXT).unwrap();
    assert_eq!(imported.report.tolerance.source, "declared_uncertainty");
    assert!(
        (imported.report.tolerance.declared_uncertainty_mm.unwrap() - 1e-7).abs() <= 1e-18
    );
    assert_eq!(imported.report.tolerance.tolerance_mm, imported.model.tolerance_mm);
}
