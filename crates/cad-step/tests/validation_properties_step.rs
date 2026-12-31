//! The volume, area and centroid that another system can compare with what it reads.
//! `scripts/verify-step-validation-properties.py` reads the files with OpenCascade.
use brep_core::Model;
use cad_step::{
    StepLengthUnit, export_step_v9_measured,
    step_interchange_v3::{import_step_v9_with_metadata, step_xde::StepValidationKind},
};

fn cases() -> Vec<(&'static str, Model)> {
    vec![
        ("tube", brep_core::tube(5., 3., 10.).unwrap()),
        ("box", brep_core::cuboid([3., -2., 5.], [40., 30., 7.]).unwrap()),
        ("ring", brep_core::torus(8., 2.5).unwrap()),
        ("ball", brep_core::sphere(6.).unwrap()),
    ]
}

#[test]
fn every_unit_states_the_same_solid() {
    let folder = std::env::var_os("STEP_VALIDATION_OUTPUT").map(std::path::PathBuf::from);
    for (name, model) in cases() {
        for (suffix, unit) in [
            ("mm", StepLengthUnit::Millimetre),
            ("m", StepLengthUnit::Metre),
            ("inch", StepLengthUnit::Inch),
        ] {
            let text = export_step_v9_measured(&model, unit, &[]).unwrap().0;
            assert_eq!(text.matches("geometric validation property").count(), 3, "{name} {suffix}");
            let found = |text: &str| {
                let (read, _, _, scene) = import_step_v9_with_metadata(text).unwrap();
                let kinds = scene.xde.validation_diagnostics(&read, 1e-7, 1e-4).unwrap();
                assert!(scene.xde.validated_product().is_some());
                kinds.into_iter().map(|row| row.property).collect::<Vec<_>>()
            };
            assert!(found(&text).is_empty(), "{name} {suffix}");
            // A volume that is off by a hundredth has to be noticed by every reader.
            let start = text.find("VOLUME_MEASURE(").unwrap() + "VOLUME_MEASURE(".len();
            let end = start + text[start..].find(')').unwrap();
            let volume = text[start..end].parse::<f64>().unwrap() * 1.01;
            let wrong = format!("{}{volume:E}{}", &text[..start], &text[end..]);
            assert_eq!(found(&wrong), [StepValidationKind::Volume], "{name} {suffix}");
            if let Some(folder) = &folder {
                std::fs::write(folder.join(format!("{name}-{suffix}.step")), &text).unwrap();
                std::fs::write(folder.join(format!("{name}-{suffix}-wrong.step")), &wrong).unwrap();
            }
        }
    }
}

/// A sheet has no volume to state.
#[test]
fn a_sheet_states_nothing() {
    let mut sheet = brep_core::cuboid([0.; 3], [1.; 3]).unwrap();
    let shell = sheet.bodies[0].outer_shell;
    sheet.0.bodies.clear();
    sheet.1.bodies.clear();
    sheet.0.shells[shell].closed = false;
    let text = export_step_v9_measured(&sheet, StepLengthUnit::Millimetre, &[]).unwrap().0;
    assert!(!text.contains("geometric validation property"));
}
