//! Open CASCADE 8 writer fixtures, with identifying fields anonymized.
//! scripts/cad_kernel_protocols.py independently regenerates the shapes.
use brep_core::analysis::mass_properties;
use cad_step::{export_step_v9, import_step_geometry, import_step_v9, import_step_v10};
use std::f64::consts::PI;

const SPHERE: &str = include_str!("fixtures/sphere-ap203.step");
const TORUS: &str = include_str!("fixtures/torus-ap214.step");
const SECTOR: &str = include_str!("fixtures/sector-ap242.step");
const ARC: &str = include_str!("fixtures/cylinder-arc-ap242.step");
const CONE: &str = include_str!("fixtures/cone-tip-ap242.step");
const OBLIQUE: &str = include_str!("fixtures/inclined-bore-ap242.step");

fn cycle(text: &str, protocol: &str, volume: f64, collapsed: usize, action: Option<&str>) {
    let input = import_step_geometry(text).unwrap();
    assert_eq!(input.protocol, protocol);
    assert_eq!(
        input
            .report
            .metadata_loss
            .contains(&format!("{}.geometry_only", protocol.to_ascii_lowercase())),
        protocol != "AP242"
    );
    if let Some(action) = action {
        let proofs = input
            .report
            .trim_repairs
            .iter()
            .filter(|x| x.action == action)
            .collect::<Vec<_>>();
        assert_eq!(
            proofs.len(),
            if action == "ellipticCylinderSection" {
                2
            } else {
                1
            }
        );
        assert!(proofs.iter().all(|p| p.agreement_cells > 0));
    }
    let (m, _, r) = import_step_v9(&export_step_v9(&input.model).unwrap().0).unwrap();
    assert!(r.identity.preserved);
    for model in [&input.model, &m] {
        model.validate_continuous(1_000_000).unwrap();
        assert!(model.persistent_naming_complete());
        assert_eq!(
            model.edges.iter().filter(|e| e.degenerate).count(),
            collapsed
        );
        let p = mass_properties(model, 1e-6, 1_000_000).unwrap();
        assert!(
            (p.signed_volume_mm3 - volume).abs() < 1e-7,
            "{} versus {volume}",
            p.signed_volume_mm3
        );
    }
}

#[test]
fn protocols_do_not_change_the_document_contract() {
    for text in [SPHERE, TORUS] {
        assert!(import_step_v9(text).is_err());
        assert!(import_step_v10(text).is_err());
    }
    cycle(SPHERE, "AP203", 500. * PI / 3., 2, Some("sphereVertexLoop"));
    cycle(TORUS, "AP214", 64. * PI * PI, 0, None);
}
#[test]
fn partial_curves_keep_their_original_quadrant_clocks() {
    cycle(SECTOR, "AP242", 64. * PI / 3., 2, Some("spherePole"));
    cycle(ARC, "AP242", 28. * PI, 0, None);
    cycle(CONE, "AP242", 48. * PI, 1, Some("coneApex"));
}
#[test]
fn continuous_elliptic_traces_survive_an_analytic_to_nurbs_exchange() {
    cycle(
        OBLIQUE,
        "AP242",
        480. - PI * 1.3 * 1.3 * 5. * 1.09f64.sqrt(),
        0,
        Some("ellipticCylinderSection"),
    );
}
#[test]
fn two_interleaved_seams_are_assigned_by_their_incident_edges() {
    for (u, v) in [(true, false), (false, true), (true, true)] {
        let mut text = TORUS.to_owned();
        if u {
            text = text.replace("(#30,#42)", "(#42,#30)");
        }
        if v {
            text = text.replace("(#57,#64)", "(#64,#57)");
        }
        assert_ne!(text, TORUS);
        let m = import_step_geometry(&text).unwrap().model;
        assert_eq!(m.edges.len(), 2);
        m.validate_continuous(100000).unwrap();
    }
}
#[test]
fn headers_are_records_not_lines_or_substring_matches() {
    let text = SPHERE
        .replace(
            "Open CASCADE Model",
            "O''Brien DATA; FILE_SCHEMA((''AUTOMOTIVE_DESIGN''));",
        )
        .replace(
            "\nFILE_SCHEMA((",
            "\nfile_schema /* ' ; DATA; ENDSEC; */ ((",
        )
        .replace("HEADER;", "header  ;")
        .replace("DATA;\n#1", "data /* ignored */ ; #1")
        .replace("ENDSEC;", "endsec ;")
        .replace('\n', " ");
    assert_eq!(import_step_geometry(&text).unwrap().protocol, "AP203");
}
#[test]
fn a_pole_vertex_beside_its_sphere_goes_onto_it() {
    let exact = import_step_geometry(SPHERE).unwrap();
    let missed = import_step_geometry(&SPHERE.replacen("-5.))", "-4.999))", 1)).unwrap();
    assert_eq!(missed.model.vertices, exact.model.vertices);
    let widened = |i: &cad_step::StepGeometryImport| i.report.metadata_loss.iter().any(|m| m == "geometry.tolerance_widened");
    assert!(widened(&missed) && !widened(&exact));
}
#[test]
fn unknown_geometry_and_invalid_schema_or_trim_are_refused() {
    for (text, from, to) in [
        (SPHERE, "-5.))", "-4.98))"),
        (
            SPHERE,
            "CONFIG_CONTROL_DESIGN",
            "CONFIG_CONTROL_DESIGN_TYPO",
        ),
        (
            SPHERE,
            "CONFIG_CONTROL_DESIGN",
            "CONFIG_CONTROL_DESIGN { 1 0 10303 214 1 1 1 }",
        ),
        (
            SPHERE,
            "CONFIG_CONTROL_DESIGN",
            "CONFIG_CONTROL_DESIGN','AUTOMOTIVE_DESIGN",
        ),
        (
            SPHERE,
            "FILE_SCHEMA((",
            "FILE_SCHEMA(('CONFIG_CONTROL_DESIGN'));FILE_SCHEMA((",
        ),
        (
            SPHERE,
            "ENDSEC;\nEND-ISO",
            "#300=NOT_A_META_ENTITY('');ENDSEC;\nEND-ISO",
        ),
        (SPHERE, "END-ISO-10303-21;", "END-ISO-10303-21; /*"),
        (TORUS, "(#30,#42)", "(#30,#30)"),
        (CONE, "#32,0.,0.982793723247", "#32,-0.001,0.982793723247"),
        (OBLIQUE, "8.022837491738", "8.122837491738"),
        (OBLIQUE, "2.454369260609", "2.654369260609"),
    ] {
        let amended = text.replacen(from, to, 1);
        assert_ne!(amended, text, "No substitution for {from}");
        assert!(import_step_geometry(&amended).is_err(), "Accepted {to}");
    }
}
