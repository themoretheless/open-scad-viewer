//! T01.2 acceptance: a NIST AP203 geometry-only original is read as AP203 and
//! routed through the protocol-independent geometry import.
//!
//! The fixture is the verbatim public-domain NIST MBE PMI corpus file
//! `nist_ftc_11_asme1_rb.stp`; the hash guard pins the exact bytes the
//! qualification record refers to.
use sha2::{Digest, Sha256};

const FTC11: &str = include_str!("fixtures/nist-ftc-11-ap203.stp");
const FTC11_SHA256: &str = "a5abfea460499dc31bc812aca68917948a117565fea4f5a080e36eb32f39650d";

fn with_schema(schema: &str) -> String {
    let replaced = FTC11.replace(
        "FILE_SCHEMA(('CONFIG_CONTROL_DESIGN'))",
        &format!("FILE_SCHEMA(('{schema}'))"),
    );
    assert_ne!(replaced, FTC11, "fixture header changed");
    replaced
}

#[test]
fn fixture_is_the_verbatim_nist_ftc_11_original() {
    let hex: String = Sha256::digest(FTC11.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(hex, FTC11_SHA256);
}

#[test]
fn ap203_long_form_mim_lf_identifier_is_recognised() {
    use cad_step::step_interchange::{StepProtocol, inspect_step_schema};
    // NIST writes the AP203 long form with 403 in its object identifier.
    let text = with_schema(
        "AP203_CONFIGURATION_CONTROLLED_3D_DESIGN_OF_MECHANICAL_PARTS_AND_ASSEMBLIES_MIM_LF { 1 0 10303 403 2 1 2}",
    );
    let report = inspect_step_schema(&text).expect("schema inspection");
    assert!(report.supports(StepProtocol::Ap203));
    // The plain short name keeps 203 and must stay AP203 as well.
    assert!(inspect_step_schema(FTC11).expect("short schema").supports(StepProtocol::Ap203));
}

#[test]
fn ap203_headers_with_a_foreign_protocol_number_are_refused() {
    for schema in [
        "AP203_CONFIGURATION_CONTROLLED_3D_DESIGN_OF_MECHANICAL_PARTS_AND_ASSEMBLIES_MIM_LF { 1 0 10303 214 2 1 2}",
        "CONFIG_CONTROL_DESIGN { 1 0 10303 214 1 1 1 }",
        "CONFIG_CONTROL_DESIGN { 1 0 10303 403 1 1 1 }",
    ] {
        assert!(
            cad_step::import_step_geometry(&with_schema(schema)).is_err(),
            "accepted foreign header {schema}"
        );
    }
}

#[test]
fn nist_ftc_11_ap203_opens_as_a_six_face_body() {
    let imported = cad_step::import_step_geometry(FTC11).expect("AP203 geometry import");
    assert_eq!(imported.protocol, "AP203");
    assert_eq!(imported.model.faces.len(), 6);
    assert!(
        imported
            .report
            .metadata_loss
            .iter()
            .any(|loss| loss == "ap203.geometry_only")
    );
}
