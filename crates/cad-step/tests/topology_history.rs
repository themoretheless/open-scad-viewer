use brep_core::{Model, TopoId, TopoKind, TopologyLineageRecord, cuboid};
use cad_step::{
    StepLengthUnit, export_step_v9, export_step_v9_in_units, import_step_v9, import_step_v10,
};

fn edited(x: f64) -> Model {
    let mut m = cuboid([0.; 3], [x, 3., 4.]).unwrap();
    let old = TopoId::derive(TopoKind::Face, "opening", "part", "source", b"previous");
    m.1.lineage.push(TopologyLineageRecord {
        operation: "split".into(),
        entity_kind: "face".into(),
        parents: vec![old],
        children: m.1.faces[1..3].to_vec(),
    });
    m.refresh_change_set_from_identities();
    let anchor = &mut m.1.change_set.changes[0];
    anchor.anchor = Some("Плоскость ‘Б’ — α's \\ 🛠".repeat(200));
    anchor.provenance.operand = Some("Стойка 1".into());
    m.validate().unwrap();
    m
}

fn swap_chunks(text: &str) -> String {
    let prefix = "REPRESENTATION('OSCAD_HISTORY/1',(";
    let (start, rest) = text.split_once(prefix).unwrap();
    let (links, end) = rest.split_once(')').unwrap();
    let mut refs: Vec<_> = links.split(',').collect();
    assert!(refs.len() > 1);
    refs.reverse();
    format!("{start}{prefix}{}){end}", refs.join(","))
}

#[test]
fn change_set_and_unicode_anchors_survive_units_and_unordered_representation_items() {
    let m = edited(2.);
    for unit in [
        StepLengthUnit::Millimetre,
        StepLengthUnit::Inch,
        StepLengthUnit::Metre,
        StepLengthUnit::Centimetre,
    ] {
        let (text, _, info) = export_step_v9_in_units(&m, unit, true).unwrap();
        assert!(info.metadata_loss.is_empty());
        assert!(text.is_ascii());
        assert!(text.contains("PROPERTY_DEFINITION('OSCAD_HISTORY/1'"));
        let text = swap_chunks(&text);
        let (model, _, info) = import_step_v9(&text).unwrap();
        assert!(info.identity.preserved);
        assert_eq!(model.1, m.1);
        assert_eq!(import_step_v10(&text).unwrap().0.1, m.1);
    }
}

#[test]
fn refuse_modified_duplicated_or_detached_journals() {
    let text = export_step_v9(&edited(2.)).unwrap().0;
    let at = text.find("OSCAD_HISTORY/1:0','").unwrap() + "OSCAD_HISTORY/1:0','".len();
    let mut bad = text.clone();
    bad.replace_range(at..at + 1, if &bad[at..at + 1] == "x" { "a" } else { "x" });
    for file in [
        bad,
        text.replace("OSCAD_HISTORY/1:1", "OSCAD_HISTORY/1:0"),
        text.replace(
            "PROPERTY_DEFINITION('OSCAD_HISTORY/1'",
            "PROPERTY_DEFINITION('Detached'",
        ),
        text.replace(
            "REPRESENTATION('OSCAD_HISTORY/1',(",
            "REPRESENTATION('Detached',(",
        ),
        text.replace("SI_UNIT(.MILLI.,.METRE.)", "SI_UNIT(.CENTI.,.METRE.)"),
    ] {
        assert_ne!(text, file);
        assert!(import_step_v9(&file).is_err());
    }
    // Replace every property row with a well-formed one from another part.
    let different = export_step_v9(&edited(5.)).unwrap().0;
    let start = "DESCRIPTIVE_REPRESENTATION_ITEM('OSCAD_HISTORY/1:0'";
    let donor = different.split_once(start).unwrap().1;
    let fake = format!("{}{start}{donor}", text.split_once(start).unwrap().0);
    assert!(
        import_step_v9(&fake)
            .unwrap_err()
            .message
            .contains("represented part")
    );
}

#[test]
fn unedited_parts_keep_a_plain_ap242_representation() {
    let m = cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let (text, _, info) = export_step_v9(&m).unwrap();
    assert!(info.metadata_loss.is_empty());
    assert!(!text.contains("OSCAD_HISTORY"));
    assert_eq!(import_step_v9(&text).unwrap().0.1, m.1);
}

#[test]
fn history_cannot_raise_the_geometric_tolerance_or_authorize_sewing() {
    let mut m = edited(2.);
    let edge = m.1.edges[0];
    m.1.local_tolerances_mm.insert(edge, 1e-4);
    m.1.sewed_edges.insert(edge);
    let text = export_step_v9(&m).unwrap().0;
    let (back, _, _) = import_step_v9(&text).unwrap();
    assert_eq!(back.1.lineage, m.1.lineage);
    assert_eq!(back.1.change_set, m.1.change_set);
    assert!(back.1.local_tolerances_mm.is_empty());
    assert!(back.1.sewed_edges.is_empty());
    assert_eq!(back.tolerance_mm, m.tolerance_mm);
}
