use cad_step::{
    StepAssemblyOccurrence, StepSharedAssembly, export_step_shared_assembly, export_step_v10,
    import_step_v10, import_step_v10_with_pmi,
    step_pmi::{GeometricToleranceKind, PmiErrorKind},
};

const BRACKET: &str = include_str!("fixtures/curved-bracket-ap242.step");
const ATTRIBUTES: &str = include_str!("fixtures/curved-bracket-tolerances.p21inc");
fn extend(text: &str, attrs: &str) -> String {
    let (first, last) = text.rsplit_once("ENDSEC;").unwrap();
    format!("{first}{attrs}\nENDSEC;{last}")
}

#[test]
fn qualified_import_keeps_source_graph_face_ids_datum_chain_and_millimetres() {
    let orig = import_step_v10(BRACKET).unwrap().0;
    let source = extend(BRACKET, ATTRIBUTES);
    let report = import_step_v10_with_pmi(&source).unwrap();
    let data = report.pmi.unwrap();
    assert_eq!(orig.1, report.model.1);
    assert_eq!(data.tolerances.len(), 2);
    assert_eq!(data.datum_features.len(), 1);
    let t = &data.tolerances[0];
    assert_eq!(t.kind, GeometricToleranceKind::Parallelism);
    assert!((t.magnitude - 0.025).abs() < 1e-14);
    assert_eq!(t.face_id, orig.1.faces[7]);
    let d = &t.datum_references[0].datums[0];
    assert_eq!(d.label, "A");
    assert_eq!(d.face_id, orig.1.faces[6]);
    assert_eq!(data.tolerances[1].kind, GeometricToleranceKind::Flatness);
    assert_eq!(data.tolerances[1].magnitude, 0.05);
    let again = export_step_v10(&report.document).unwrap();
    assert_eq!(again, source);
    assert_eq!(import_step_v10_with_pmi(&again).unwrap().pmi.unwrap(), data);
}

#[test]
fn ambiguous_or_incompatible_tolerances_do_not_bind_or_overwrite_geometry() {
    for (attrs, kind) in [
        (
            ATTRIBUTES.replace("#10,#499", "#10,(#490,#499)"),
            PmiErrorKind::DanglingFace,
        ),
        (
            ATTRIBUTES.replace("#10,#499", "#10,(#499,#509)"),
            PmiErrorKind::DanglingFace,
        ),
        (
            ATTRIBUTES.replace("25.),#707", "25.),#510"),
            PmiErrorKind::MalformedSemantic,
        ),
        (
            ATTRIBUTES.replace("LENGTH_MEASURE(25.", "PLANE_ANGLE_MEASURE(25."),
            PmiErrorKind::MalformedSemantic,
        ),
        (
            ATTRIBUTES.replace(",$,#708,#701", ",$,$,#701"),
            PmiErrorKind::UnsupportedEntity,
        ),
        (
            ATTRIBUTES.replace("25.),#707", "-1.),#707"),
            PmiErrorKind::MalformedSemantic,
        ),
    ] {
        let r = import_step_v10_with_pmi(&extend(BRACKET, &attrs)).unwrap();
        assert_eq!(r.model.faces.len(), 8);
        assert_eq!(r.pmi.unwrap_err().kind, kind, "{attrs}");
    }
}

#[test]
fn converted_length_and_unicode_name_are_independent_of_body_units() {
    let attrs = ATTRIBUTES
        .replace("25.),#707", "0.125),#712")
        .replace("'flat'", r"'\X2\041F043B043E0441043A\X0\'");
    let source = extend(
        BRACKET,
        &format!(
            "{attrs}
#712=(CONVERSION_BASED_UNIT('INCH',#713) LENGTH_UNIT() NAMED_UNIT(#714));
#713=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#509);
#714=DIMENSIONAL_EXPONENTS(1.,0.,0.,0.,0.,0.,0.);"
        ),
    );
    let pmi = import_step_v10_with_pmi(&source).unwrap().pmi.unwrap();
    assert_eq!(pmi.tolerances[0].magnitude, 3.175);
    assert_eq!(pmi.tolerances[1].name, "Плоск");
}

#[test]
fn repeated_definition_cannot_pick_the_last_materialized_occurrence() {
    let pose = |x| StepAssemblyOccurrence {
        definition: 0,
        transform: [
            [1., 0., 0., x],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    };
    let body = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let doc = StepSharedAssembly::from_placed_solids(vec![body], vec![pose(0.), pose(5.)]).unwrap();
    let source = export_step_shared_assembly(&doc).unwrap();
    let entity = |kind: &str| {
        source
            .lines()
            .find(|l| l.contains(kind))
            .unwrap()
            .split_once('=')
            .unwrap()
            .0
    };
    let face = entity("=ADVANCED_FACE(");
    let rep = entity("=ADVANCED_BREP_SHAPE_REPRESENTATION(");
    let source = extend(
        &source,
        &format!(
            "
#80001=SHAPE_ASPECT('top','',$,.T.);
#80002=GEOMETRIC_ITEM_SPECIFIC_USAGE('','',#80001,{rep},{face});
#80003=SI_UNIT(.MILLI.,.METRE.);
#80004=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.1),#80003);
#80005=FLATNESS_TOLERANCE('flat','',#80004,#80001);"
        ),
    );
    let r = import_step_v10_with_pmi(&source).unwrap();
    assert_eq!(r.model.bodies.len(), 2);
    let err = r.pmi.unwrap_err();
    assert_eq!(err.kind, PmiErrorKind::DanglingFace);
    assert_eq!(err.entity, Some(80005));
}

#[test]
fn drawing_scale_and_explicit_links_do_not_walk_into_model_edge_curves() {
    let attrs=format!("{ATTRIBUTES}
#720=ANNOTATION_CURVE_OCCURRENCE('t',(#726),#721);
#721=POLYLINE('mark',(#722,#723));
#722=CARTESIAN_POINT('',(0.,1.,2.));
#723=CARTESIAN_POINT('',(2.5,3.,4.));
#724=COLOUR_RGB('blue',0.,0.,1.);
#725=CURVE_STYLE('',#731,POSITIVE_LENGTH_MEASURE(0.1),#724);
#726=PRESENTATION_STYLE_ASSIGNMENT((#725));
#727=DRAUGHTING_MODEL('PMI',(#720),#728);
#728=(GEOMETRIC_REPRESENTATION_CONTEXT(3) GLOBAL_UNIT_ASSIGNED_CONTEXT((#730,#510,#511)) REPRESENTATION_CONTEXT('PMI','3D'));
#729=DRAUGHTING_MODEL_ITEM_ASSOCIATION('','',#711,#727,#720);
#730=(LENGTH_UNIT() NAMED_UNIT(*) SI_UNIT(.CENTI.,.METRE.));
#731=DRAUGHTING_PRE_DEFINED_CURVE_FONT('continuous');");
    let source = extend(BRACKET, &attrs);
    let parsed = import_step_v10_with_pmi(&source).unwrap().pmi.unwrap();
    assert_eq!(parsed.presentation_polylines.len(), 1);
    let mark = &parsed.presentation_polylines[0];
    assert_eq!(mark.semantic_entity, Some(711));
    assert_eq!(mark.points, [[0., 10., 20.], [25., 30., 40.]]);
    assert_eq!(parsed.tolerances[1].magnitude, 0.05);
    let conflict = extend(&source, "#732=DRAUGHTING_MODEL('other',(#720),#508);");
    assert_eq!(
        import_step_v10_with_pmi(&conflict)
            .unwrap()
            .pmi
            .unwrap_err()
            .kind,
        PmiErrorKind::InvalidPresentation
    );
}

#[test]
fn common_datum_elements_preserve_member_order_and_modifiers() {
    let a = ATTRIBUTES.replace("#703,$);", "(#743,#742),$);");
    let source=extend(BRACKET,&format!("{a}
#740=DATUM('reference2','',#4,.F.,'B');
#741=GEOMETRIC_ITEM_SPECIFIC_USAGE('reference2','',#740,#10,#443);
#742=DATUM_REFERENCE_ELEMENT('',$,#4,.F.,#703,$);
#743=DATUM_REFERENCE_ELEMENT('',$,#4,.F.,#740,(SIMPLE_DATUM_REFERENCE_MODIFIER(.MAXIMUM_MATERIAL_REQUIREMENT.)));"));
    let pmi = import_step_v10_with_pmi(&source).unwrap().pmi.unwrap();
    let first = &pmi.tolerances[0].datum_references[0];
    assert_eq!(
        first
            .datums
            .iter()
            .map(|d| d.label.as_str())
            .collect::<Vec<_>>(),
        ["B", "A"]
    );
    assert_eq!(first.datums[0].modifiers[0].symbol(), "M");
    assert!(first.datums[1].modifiers.is_empty() && first.modifiers.is_empty());
    assert!(pmi.to_json().unwrap().contains("\"modifiers\":[\"M\"]"));
}

use cad_step::{
    StepDatumInput, StepLengthUnit, StepToleranceInput, append_step_presentation,
    append_step_tolerances, export_step_v9_in_units, step_pmi::PmiPresentationLayout,
};
use std::collections::BTreeMap;
fn requests(text: &str) -> [StepToleranceInput; 2] {
    let model = import_step_v10(text).unwrap().0;
    let ids = model.1.faces;
    let flat = StepToleranceInput {
        name: r#"Плоскость 😀 л'в\м"#.into(),
        kind: GeometricToleranceKind::Flatness,
        face_id: ids[7],
        magnitude_mm: 0.025,
        datums: vec![],
    };
    let para = StepToleranceInput {
        name: "align".into(),
        kind: GeometricToleranceKind::Parallelism,
        magnitude_mm: 0.03,
        datums: vec![StepDatumInput {
            label: "A".into(),
            face_id: ids[6],
        }],
        ..flat.clone()
    };
    [flat, para]
}

#[test]
fn append_then_attach_frames_retains_bindings_and_every_original_entity() {
    let changes = requests(BRACKET);
    let before = import_step_v10(BRACKET).unwrap().0;
    let authored = append_step_tolerances(BRACKET, &changes).unwrap();
    let text = export_step_v10(&authored.document).unwrap();
    for line in BRACKET.lines().filter(|l| l.starts_with('#')) {
        assert!(text.contains(line), "{line}")
    }
    let data = authored.pmi.unwrap();
    assert_eq!(data.tolerances.len(), 2);
    assert_eq!(data.datum_features.len(), 1);
    assert_eq!(data.tolerances[0].name, changes[0].name);
    assert_eq!(
        data.tolerances[1].datum_references[0].datums[0].face_id,
        before.1.faces[6]
    );
    let mut places = BTreeMap::new();
    let links = [
        data.datum_features[0].entity,
        data.tolerances[0].entity,
        data.tolerances[1].entity,
    ];
    for (i, entity) in links.into_iter().enumerate() {
        assert!(append_step_presentation(&text, &places, 1.).is_err());
        places.insert(
            entity,
            PmiPresentationLayout {
                anchor: [5., 5., if i == 0 { 0. } else { 5. }],
                frame_origin: [25., 5. * i as f64, 8.],
            },
        );
    }
    let framed = append_step_presentation(&text, &places, 1.).unwrap();
    assert_eq!(framed.model, before);
    let drawing = framed.pmi.unwrap();
    assert_eq!(drawing.tolerances, data.tolerances);
    assert_eq!(drawing.datum_features, data.datum_features);
    for id in links {
        assert!(
            drawing
                .presentation_polylines
                .iter()
                .any(|p| p.semantic_entity == Some(id) && p.points.contains(&places[&id].anchor))
        )
    }
    let mut extra = changes[1].clone();
    extra.magnitude_mm = 0.4;
    let with_extra = append_step_tolerances(&export_step_v10(&framed.document).unwrap(), &[extra])
        .unwrap()
        .pmi
        .unwrap();
    assert_eq!(with_extra.datum_features, data.datum_features);
    assert_eq!(with_extra.tolerances.len(), 3);
    assert_eq!(
        with_extra.presentation_polylines,
        drawing.presentation_polylines
    );
}

#[test]
fn authoring_keeps_units_and_never_accepts_stale_or_conflicting_targets() {
    let changes = requests(BRACKET);
    let mut wrong = changes[1].clone();
    wrong.datums[0].face_id = import_step_v10(BRACKET).unwrap().0.1.faces[0];
    assert!(append_step_tolerances(BRACKET, &[changes[1].clone(), wrong]).is_err());
    let mut wrong = changes[1].clone();
    wrong.datums[0].face_id = wrong.face_id;
    assert!(append_step_tolerances(BRACKET, &[wrong]).is_err());
    let mut wrong = changes[1].clone();
    wrong.datums.clear();
    assert!(append_step_tolerances(BRACKET, &[wrong]).is_err());
    let body = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    for unit in [
        StepLengthUnit::Millimetre,
        StepLengthUnit::Centimetre,
        StepLengthUnit::Metre,
        StepLengthUnit::Inch,
    ] {
        let text = export_step_v9_in_units(&body, unit, false).unwrap().0;
        assert!(append_step_tolerances(&text, &changes).is_err());
        let m = import_step_v10(&text).unwrap().0;
        let change = StepToleranceInput {
            face_id: m.1.faces[2],
            ..changes[0].clone()
        };
        let result = append_step_tolerances(&text, &[change]).unwrap();
        assert_eq!(result.model, m);
        let t = &result.pmi.unwrap().tolerances[0];
        assert_eq!(t.magnitude, 0.025);
        assert_eq!(t.face_id, m.1.faces[2]);
    }
}

#[test]
fn legacy_datum_set_uses_rank_and_refuses_mixed_systems() {
    let attrs = format!(
        "{ATTRIBUTES}
#740=DATUM('reference2','',#4,.F.,'B');
#741=GEOMETRIC_ITEM_SPECIFIC_USAGE('reference2','',#740,#10,#443);
#742=DATUM_REFERENCE(1,#703);
#743=DATUM_REFERENCE(2,#740);"
    );
    let report = |refs: &str| {
        import_step_v10_with_pmi(&extend(
            BRACKET,
            &attrs.replace("((#706))", &format!("(({refs}))")),
        ))
        .unwrap()
        .pmi
    };
    let p = report("#743,#742").unwrap();
    let refs = &p.tolerances[0].datum_references;
    assert_eq!(refs[0].datums[0].label, "A");
    assert_eq!(refs[1].datums[0].label, "B");
    for refs in ["#743,#743", "#706,#742", "#706,#706"] {
        assert_eq!(
            report(refs).unwrap_err().kind,
            PmiErrorKind::MalformedSemantic
        );
    }
}

#[test]
fn explicit_metre_measure_in_mm_representation_retains_value_and_warns() {
    let attrs = ATTRIBUTES
        .replace(".MICRO.,.METRE.", "$,.METRE.")
        .replace("25.),#707", "2.5E-02),#707");
    let p = import_step_v10_with_pmi(&extend(BRACKET, &attrs))
        .unwrap()
        .pmi
        .unwrap();
    assert_eq!(p.tolerances[0].magnitude, 25.);
    let notes = p
        .diagnostics
        .iter()
        .filter(|d| d.kind == cad_step::step_pmi::PmiDiagnosticKind::ToleranceUnitDiffers)
        .collect::<Vec<_>>();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].entity, Some(709));
    assert!(notes[0].message.contains("25 mm"));
}
