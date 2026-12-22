//! T01.6 acceptance: AP214 wireframe M6 opens as three circles and two
//! guides; external NIST and CAx-IF originals mark skipped presentation and
//! annotation entities in the report.
use cad_step::{
    StepSplineSet, import_step_geometry, import_step_splines, import_step_v10_with_pmi,
};
use sha2::{Digest, Sha256};

const M6: &str = include_str!("fixtures/m6-sections-guides-ap214.step");
const PDI: &str = include_str!("fixtures/caxif-pdi-0-e5-ap242.stp");
const NIST_CTC_01: &str = include_str!("fixtures/nist-ctc-01-ap242-e1.stp");
const NIST_FTC_11: &str = include_str!("fixtures/nist-ftc-11-ap203.stp");

fn sha256(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn near(actual: f64, expected: f64, tolerance: f64) -> bool {
    (actual - expected).abs() <= tolerance
}

#[test]
fn frozen_external_fixtures_match_recorded_hashes() {
    assert_eq!(sha256(M6), "d66697e3aca70f599a28bf44c10b26744a1ccd2e8063c47f1455d9d9f700bee8");
    assert_eq!(sha256(PDI), "1364eff92f36506a85555a300623d583b3648746d71cf66e342278b666f73642");
    assert_eq!(sha256(NIST_CTC_01), "85a5752da05f53c456ca3a9e038c90358e1d5a3141d1f0d6e5f0970f2356e821");
    assert_eq!(sha256(NIST_FTC_11), "a5abfea460499dc31bc812aca68917948a117565fea4f5a080e36eb32f39650d");
}

#[test]
fn m6_wireframe_opens_as_three_circles_and_two_guides() {
    let exchange = import_step_splines(M6).unwrap();
    assert_eq!(exchange.protocol, "AP214");
    assert_eq!(exchange.millimetres_per_unit, 1.0);
    assert_eq!(exchange.uncertainty_mm, Some(1e-7));
    assert!(exchange.basis_windows.is_empty());
    let curves = match &exchange.geometry {
        StepSplineSet::Curves(curves) => curves,
        StepSplineSet::Surfaces(_) => panic!("M6 is a wireframe curve set"),
    };
    assert_eq!(curves.len(), 5);
    let expected = [(0., 10.), (20., 14.), (50., 9.)];
    let mut circles = [false; 3];
    let mut guides = 0;
    for curve in curves {
        let domain = curve.domain();
        let start = curve.evaluate(domain[0]).unwrap().point;
        if curve.control_points.len() == 3 {
            guides += 1;
            assert_eq!(curve.degree, 2);
            assert_eq!(curve.weights, vec![1.; 3]);
            let cps = &curve.control_points;
            let sign = if cps[0][0] < 0. { -1. } else { 1. };
            assert!(near(cps[0][0], sign * 10., 1e-8));
            assert!(near(cps[0][2], 0., 1e-8));
            assert!(near(cps[1][0], sign * (56. / 3.), 1e-8));
            assert!(near(cps[1][2], 25., 1e-8));
            assert!(near(cps[2][0], sign * 9., 1e-8));
            assert!(near(cps[2][2], 50., 1e-8));
            for point in cps {
                assert!(near(point[1], 0., 1e-8));
            }
            continue;
        }
        if let Some(index) = expected
            .iter()
            .position(|(z, r)| near(start[0], *r, 1e-8) && near(start[1], 0., 1e-8) && near(start[2], *z, 1e-8))
        {
            circles[index] = true;
            let (z, radius) = expected[index];
            assert!(near(domain[1] - domain[0], 4., 1e-12), "full circle domain {domain:?}");
            for step in 0..=16 {
                let t = domain[0] + (domain[1] - domain[0]) * f64::from(step) / 16.;
                let point = curve.evaluate(t).unwrap().point;
                assert!(near(point[0].hypot(point[1]), radius, 1e-8), "circle radius {point:?}");
                assert!(near(point[2], z, 1e-8), "circle height {point:?}");
            }
        } else {
            panic!("unclassified M6 curve start {start:?}");
        }
    }
    assert_eq!(circles, [true; 3]);
    assert_eq!(guides, 2);
}

#[test]
fn caxif_pdi_import_marks_skipped_annotation_entities() {
    let imported = import_step_v10_with_pmi(PDI).unwrap();
    assert_eq!(imported.model.faces.len(), 8);
    let document = imported.document;
    for required in [
        "ANNOTATION_PLACEHOLDER_OCCURRENCE_WITH_LEADER_LINE",
        "APLL_POINT",
        "ANNOTATION_TO_MODEL_LEADER_LINE",
        "V5_UUID_ATTRIBUTE",
        "TESSELLATED_ANNOTATION_OCCURRENCE",
        "DRAUGHTING_CALLOUT",
    ] {
        assert!(
            document.ignored_entities.iter().any(|entity| entity == required),
            "CAx-IF report did not mark skipped {required}: {:?}",
            document.ignored_entities
        );
    }
}

#[test]
fn nist_originals_import_and_mark_skipped_metadata_entities() {
    let imported = import_step_v10_with_pmi(NIST_CTC_01).unwrap();
    let ctc = imported.model;
    let ctc_document = imported.document;
    assert_eq!(ctc.faces.len(), 117);
    for required in [
        "ALL_AROUND_SHAPE_ASPECT",
        "GEOMETRICALLY_BOUNDED_WIREFRAME_SHAPE_REPRESENTATION",
        "TESSELLATED_ANNOTATION_OCCURRENCE",
        "GEOMETRIC_TOLERANCE",
    ] {
        assert!(
            ctc_document.ignored_entities.iter().any(|entity| entity == required),
            "NIST AP242 report did not mark skipped {required}: {:?}",
            ctc_document.ignored_entities
        );
    }
    let ftc = import_step_geometry(NIST_FTC_11).unwrap();
    assert_eq!(ftc.protocol, "AP203");
    assert_eq!(ftc.model.faces.len(), 6);
    assert!(ftc.report.metadata_loss.iter().any(|loss| loss == "ap203.geometry_only"));
    for required in [
        "MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION",
        "STYLED_ITEM",
        "SURFACE_STYLE_USAGE",
    ] {
        assert!(
            ftc.report.ignored_entities.iter().any(|entity| entity == required),
            "NIST AP203 report did not mark skipped {required}: {:?}",
            ftc.report.ignored_entities
        );
    }
}
