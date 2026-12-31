use cad_step::{
    StepAssemblyOccurrence, StepSharedAssembly, export_step_shared_assembly, export_step_v10,
    import_step_v10, import_step_v10_with_pmi,
    step_pmi::{GeometricToleranceKind, PmiDiagnosticKind},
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
    assert_eq!(d.face_id, Some(orig.1.faces[6]));
    assert_eq!(data.tolerances[1].kind, GeometricToleranceKind::Flatness);
    assert_eq!(data.tolerances[1].magnitude, 0.05);
    let again = export_step_v10(&report.document).unwrap();
    assert_eq!(again, source);
    assert_eq!(import_step_v10_with_pmi(&again).unwrap().pmi.unwrap(), data);
}

#[test]
fn a_tolerance_that_is_not_understood_is_named_and_the_others_stay() {
    for (attrs, why) in [
        (ATTRIBUTES.replace("25.),#707", "25.),#510"), ""),
        (
            ATTRIBUTES.replace("LENGTH_MEASURE(25.", "PLANE_ANGLE_MEASURE(25."),
            "length",
        ),
        (ATTRIBUTES.replace(",$,#708,#701", ",$,$,#701"), "magnitude"),
        (ATTRIBUTES.replace("25.),#707", "-1.),#707"), "millimetres"),
    ] {
        let r = import_step_v10_with_pmi(&extend(BRACKET, &attrs)).unwrap();
        assert_eq!(r.model.faces.len(), 8);
        let pmi = r.pmi.unwrap();
        assert_eq!(pmi.tolerances.len(), 1, "{attrs}");
        assert_eq!(pmi.tolerances[0].name, "flat");
        let note = pmi
            .diagnostics
            .iter()
            .find(|d| d.kind == PmiDiagnosticKind::Skipped);
        let note = note.unwrap_or_else(|| panic!("{attrs}"));
        assert_eq!(note.entity, Some(709));
        assert!(note.message.contains(why), "{}", note.message);
    }
}

#[test]
fn a_tolerance_of_two_faces_has_both() {
    let two = ATTRIBUTES.replace("#10,#499", "#10,(#490,#499)");
    let r = import_step_v10_with_pmi(&extend(BRACKET, &two)).unwrap();
    let pmi = r.pmi.unwrap();
    assert_eq!(pmi.tolerances.len(), 2);
    let mut both = vec![r.model.1.faces[6], r.model.1.faces[7]];
    both.sort();
    for t in &pmi.tolerances {
        assert_eq!(t.face_ids, both);
        assert_eq!(t.face_id, both[0]);
    }
    assert!(pmi.to_json().unwrap().contains("\"faceIds\":["));
    // A tolerance of the whole part names the product, not a feature.
    let whole = ATTRIBUTES.replace("$,#708,#701)", "$,#708,#4)");
    let pmi = import_step_v10_with_pmi(&extend(BRACKET, &whole))
        .unwrap()
        .pmi
        .unwrap();
    assert_eq!(pmi.tolerances[0].face_ids.len(), 8, "{:?}", pmi.diagnostics);
}

#[test]
fn sizes_and_distances_carry_their_limits_and_faces() {
    let unit = |id: usize, ty: &str, v: &str, unit: usize, name: &str| {
        let kind = if ty == "LENGTH_MEASURE" {
            "LENGTH_MEASURE_WITH_UNIT"
        } else {
            "PLANE_ANGLE_MEASURE_WITH_UNIT"
        };
        format!(
            "#{id}=({kind}() MEASURE_REPRESENTATION_ITEM() MEASURE_WITH_UNIT({ty}({v}),#{unit}) REPRESENTATION_ITEM('{name}'));\n"
        )
    };
    let mm = "LENGTH_MEASURE";
    let attrs = format!(
        "{ATTRIBUTES}
#800=DIMENSIONAL_SIZE(#701,'thickness');
#801=SHAPE_DIMENSION_REPRESENTATION('',(#810),#10);
#802=DIMENSIONAL_CHARACTERISTIC_REPRESENTATION(#800,#801);
#803=PLUS_MINUS_TOLERANCE(#804,#800);
#804=TOLERANCE_VALUE(#811,#812);
{}{}{}
#820=DIMENSIONAL_LOCATION('linear distance',$,#701,#703);
#821=SHAPE_DIMENSION_REPRESENTATION('',(#830,#831,#832),#10);
#822=DIMENSIONAL_CHARACTERISTIC_REPRESENTATION(#820,#821);
{}{}{}
#840=ANGULAR_LOCATION('angle',$,#701,#703,.EQUAL.);
#841=SHAPE_DIMENSION_REPRESENTATION('',(#842),#10);
#843=DIMENSIONAL_CHARACTERISTIC_REPRESENTATION(#840,#841);
{}#845=(NAMED_UNIT(*) PLANE_ANGLE_UNIT() SI_UNIT($,.RADIAN.));
#850=DIMENSIONAL_SIZE(#701,'diameter');
#851=DIMENSIONAL_CHARACTERISTIC_REPRESENTATION(#850,#801);
#852=PLUS_MINUS_TOLERANCE(#853,#850);
#853=LIMITS_AND_FITS('H','hole','7','');
#860=DIMENSIONAL_SIZE(#701,'radius');
#861=DIMENSIONAL_CHARACTERISTIC_REPRESENTATION(#860,#801);
#862=PLUS_MINUS_TOLERANCE(#863,#860);
#863=TOLERANCE_VALUE(#812,#811);
#870=DIMENSIONAL_SIZE(#701,'no value');",
        unit(810, mm, "12000.", 707, "nominal value"),
        unit(811, mm, "-100.", 707, ""),
        unit(812, mm, "200.", 707, ""),
        unit(830, mm, "5.", 509, "nominal value"),
        unit(831, mm, "5.5", 509, "upper limit"),
        unit(832, mm, "4.75", 509, "lower limit"),
        unit(842, "PLANE_ANGLE_MEASURE", "0.5", 845, "nominal value"),
    );
    let r = import_step_v10_with_pmi(&extend(BRACKET, &attrs)).unwrap();
    let pmi = r.pmi.unwrap();
    let (top, base) = (vec![r.model.1.faces[7]], vec![r.model.1.faces[6]]);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-12;
    let [size, distance, angle, bore] = &pmi.dimensions[..] else {
        panic!("{:?}", pmi.dimensions)
    };
    assert!(
        near(size.nominal.unwrap(), 12.) && size.name == "thickness" && size.to_face_ids.is_none()
    );
    let [low, high] = size.limits.unwrap();
    assert!(near(low, 11.9) && near(high, 12.2));
    assert_eq!((&size.face_ids, &distance.to_face_ids), (&top, &Some(base)));
    assert_eq!(
        (distance.nominal, distance.limits),
        (Some(5.), Some([4.75, 5.5]))
    );
    assert!(angle.angular && near(angle.nominal.unwrap(), 0.5_f64.to_degrees()));
    assert_eq!(bore.fit.as_deref(), Some("H7 hole"));
    let skipped: Vec<_> = (pmi.diagnostics.iter())
        .filter(|d| d.kind == PmiDiagnosticKind::Skipped)
        .map(|d| d.entity)
        .collect();
    assert_eq!(skipped, [Some(860), Some(870)]);
    assert!(pmi.to_json().unwrap().contains("\"unit\":\"deg\""));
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
fn a_tolerance_of_a_repeated_part_belongs_to_every_copy() {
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
    let pmi = r.pmi.unwrap();
    assert_eq!(pmi.tolerances[0].face_ids.len(), 2);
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
    // The picture is left out as a whole, the tolerances stay.
    let parsed = import_step_v10_with_pmi(&conflict).unwrap().pmi.unwrap();
    assert!(parsed.presentation_polylines.is_empty());
    assert_eq!(parsed.tolerances.len(), 2);
    assert!(
        parsed
            .diagnostics
            .iter()
            .any(|d| d.kind == PmiDiagnosticKind::Skipped)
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
    let authored = append_step_tolerances(BRACKET, &changes, false).unwrap();
    let text = authored.source;
    for line in BRACKET.lines().filter(|l| l.starts_with('#')) {
        assert!(text.contains(line), "{line}")
    }
    let data = authored.pmi;
    assert_eq!(data.tolerances.len(), 2);
    assert_eq!(data.datum_features.len(), 1);
    assert_eq!(data.tolerances[0].name, changes[0].name);
    assert_eq!(
        data.tolerances[1].datum_references[0].datums[0].face_id,
        Some(before.1.faces[6])
    );
    let mut places = BTreeMap::new();
    let links = [
        data.datum_features[0].entity,
        data.tolerances[0].entity,
        data.tolerances[1].entity,
    ];
    for (i, entity) in links.into_iter().enumerate() {
        assert!(append_step_presentation(&text, &places, 1., false).is_err());
        places.insert(
            entity,
            PmiPresentationLayout {
                anchor: [5., 5., if i == 0 { 0. } else { 5. }],
                frame_origin: [25., 5. * i as f64, 8.],
            },
        );
    }
    let framed = append_step_presentation(&text, &places, 1., false).unwrap();
    assert_eq!(framed.model, before);
    let drawing = framed.pmi;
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
    let with_extra = append_step_tolerances(&framed.source, &[extra], false)
        .unwrap()
        .pmi;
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
    assert!(append_step_tolerances(BRACKET, &[changes[1].clone(), wrong], false).is_err());
    let mut wrong = changes[1].clone();
    wrong.datums[0].face_id = wrong.face_id;
    assert!(append_step_tolerances(BRACKET, &[wrong], false).is_err());
    let mut wrong = changes[1].clone();
    wrong.datums.clear();
    assert!(append_step_tolerances(BRACKET, &[wrong], false).is_err());
    let body = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    for unit in [
        StepLengthUnit::Millimetre,
        StepLengthUnit::Centimetre,
        StepLengthUnit::Metre,
        StepLengthUnit::Inch,
    ] {
        let text = export_step_v9_in_units(&body, unit, false).unwrap().0;
        assert!(append_step_tolerances(&text, &changes, false).is_err());
        let m = import_step_v10(&text).unwrap().0;
        let change = StepToleranceInput {
            face_id: m.1.faces[2],
            ..changes[0].clone()
        };
        let result = append_step_tolerances(&text, &[change], false).unwrap();
        assert_eq!(result.model, m);
        let t = &result.pmi.tolerances[0];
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
        let pmi = report(refs).unwrap();
        assert!(
            pmi.tolerances
                .iter()
                .all(|t| t.entity != p.tolerances[0].entity),
            "{refs}"
        );
        assert!(
            pmi.diagnostics
                .iter()
                .any(|d| d.kind == PmiDiagnosticKind::Skipped)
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

#[test]
fn written_sizes_take_their_value_from_the_body_and_read_back() {
    use cad_step::{StepDimensionInput, StepDimensionKind as Kind, append_step_requirements};
    let model = import_step_v10(BRACKET).unwrap().0;
    let faces = &model.1.faces;
    let ask = |kind, from: usize, to: Option<usize>, deviations| StepDimensionInput {
        kind,
        face_id: faces[from],
        to_face_id: to.map(|i: usize| faces[i]),
        deviations,
    };
    let write = |rows: &[StepDimensionInput]| append_step_requirements(BRACKET, &[], rows, false);
    let mut found = [0; 4];
    for from in 0..faces.len() {
        for kind in [Kind::Diameter, Kind::Radius] {
            if let Ok(copy) = write(&[ask(kind, from, None, Some([-0.1, 0.25]))]) {
                let [row] = &copy.pmi.dimensions[..] else {
                    panic!()
                };
                let ([low, high], value) = (row.limits.unwrap(), row.nominal.unwrap());
                assert!((low - value + 0.1).abs() < 1e-12 && (high - value - 0.25).abs() < 1e-12);
                assert_eq!(copy.model.1, model.1);
                found[usize::from(kind == Kind::Radius)] += 1;
            }
        }
        for to in 0..faces.len() {
            for (slot, kind) in [(2, Kind::Distance), (3, Kind::Angle)] {
                if let Ok(copy) = write(&[ask(kind, from, Some(to), None)]) {
                    let row = &copy.pmi.dimensions[0];
                    assert_eq!(
                        (&row.face_ids[..], row.angular),
                        (&[faces[from]][..], slot == 3)
                    );
                    assert!(row.nominal.unwrap() > 0. && row.limits.is_none());
                    found[slot] += 1;
                }
            }
        }
    }
    assert!(found[2] > 0 && found[3] > 0, "{found:?}");
    // Two at once, and again on the copy.
    let first = write(&[
        ask(Kind::Distance, 6, Some(7), Some([0., 0.])),
        ask(Kind::Distance, 7, Some(6), None),
    ])
    .unwrap();
    assert_eq!(first.pmi.dimensions.len(), 2);
    let more = ask(Kind::Distance, 6, Some(7), Some([-0.5, -0.25]));
    let second = append_step_requirements(&first.source, &[], &[more], false).unwrap();
    assert_eq!(second.pmi.dimensions.len(), 3);
    for wrong in [
        ask(Kind::Diameter, 6, None, None),
        ask(Kind::Distance, 6, None, None),
        ask(Kind::Distance, 6, Some(6), None),
        ask(Kind::Distance, 6, Some(7), Some([0.2, 0.1])),
        ask(Kind::Distance, 6, Some(7), Some([f64::NAN, 0.1])),
        ask(Kind::Angle, 6, Some(7), None),
    ] {
        assert!(write(std::slice::from_ref(&wrong)).is_err(), "{wrong:?}");
    }
}

#[test]
fn the_diameter_of_a_cylinder_is_written_and_a_far_axis_is_measured() {
    use cad_step::{StepDimensionInput, StepDimensionKind as Kind, append_step_requirements};
    let place = |x| StepAssemblyOccurrence {
        definition: 0,
        transform: [
            [1., 0., 0., x],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    };
    let body = brep_core::cylinder(6., 10.).unwrap();
    let doc = StepSharedAssembly::from_placed_solids(vec![body], vec![place(0.)]).unwrap();
    let source = export_step_shared_assembly(&doc).unwrap();
    let model = import_step_v10(&source).unwrap().0;
    let mut read = Vec::new();
    for (&face_id, kind) in
        (model.1.faces.iter()).flat_map(|f| [(f, Kind::Diameter), (f, Kind::Radius)])
    {
        let row = StepDimensionInput {
            kind,
            face_id,
            to_face_id: None,
            deviations: Some([-0.1, 0.]),
        };
        if let Ok(copy) = append_step_requirements(&source, &[], &[row], false) {
            read.push((
                copy.pmi.dimensions[0].name.clone(),
                copy.pmi.dimensions[0].nominal,
            ));
        }
    }
    read.sort_by(|a, b| a.0.cmp(&b.0));
    read.dedup();
    assert_eq!(
        read,
        [("diameter".into(), Some(12.)), ("radius".into(), Some(6.))]
    );
}

/// What the review of the reading has found, one variant each.
#[test]
fn odd_files_keep_what_is_clear_and_name_the_rest() {
    let read = |more: &str| {
        let r = import_step_v10_with_pmi(&extend(BRACKET, &format!("{ATTRIBUTES}{more}"))).unwrap();
        (r.model.1.faces, r.pmi.unwrap())
    };
    let skipped = |pmi: &cad_step::step_pmi::StepPmiModel, id| {
        (pmi.diagnostics.iter())
            .any(|d| d.kind == PmiDiagnosticKind::Skipped && d.entity == Some(id))
    };
    // A member without a face does not take that of its neighbour.
    let (_, pmi) = read(
        "
#800=SHAPE_ASPECT('bare','',#4,.T.);
#801=COMPOSITE_SHAPE_ASPECT('both','',#4,.T.);
#802=SHAPE_ASPECT_RELATIONSHIP('','',#801,#701);
#803=SHAPE_ASPECT_RELATIONSHIP('','',#801,#800);
#804=FLATNESS_TOLERANCE('bare','',#710,#800);
#805=FLATNESS_TOLERANCE('both','',#710,#801);",
    );
    assert!(skipped(&pmi, 804) && pmi.tolerances.iter().any(|t| t.entity == 805));
    assert_eq!(pmi.tolerances.len(), 3);
    // A location in the long form is a distance, not a membership of the datum.
    let (faces, pmi) = read("
#800=(DIMENSIONAL_LOCATION() DIRECTED_DIMENSIONAL_LOCATION() SHAPE_ASPECT_RELATIONSHIP('linear distance',$,#701,#703));
#801=SHAPE_DIMENSION_REPRESENTATION('',(#802,#803),#10);
#802=(LENGTH_MEASURE_WITH_UNIT() MEASURE_REPRESENTATION_ITEM() MEASURE_WITH_UNIT(LENGTH_MEASURE(4.),#509) QUALIFIED_REPRESENTATION_ITEM((#805)) REPRESENTATION_ITEM('Nominal Value'));
#803=DESCRIPTIVE_REPRESENTATION_ITEM('dimensional note','theoretical');
#804=DIMENSIONAL_CHARACTERISTIC_REPRESENTATION(#800,#801);
#805=TYPE_QUALIFIER('maximum');
#806=DIMENSIONAL_CHARACTERISTIC_REPRESENTATION(#800,#801);");
    assert_eq!(pmi.datum_features[0].face_ids, [faces[6]]);
    let [row] = &pmi.dimensions[..] else {
        panic!("{:?}", pmi.diagnostics)
    };
    assert_eq!(
        (row.nominal, &row.notes[..]),
        (Some(4.), &["maximum".to_string(), "theoretical".into()][..])
    );
    // A usage that is not understood does not take the other items with it.
    let (_, pmi) = read(
        "
#800=SHAPE_ASPECT('odd','',#4,.T.);
#801=GEOMETRIC_ITEM_SPECIFIC_USAGE('','',#800,$,#499);
#802=SHAPE_ASPECT('bad \\X2\\04','',#4,.T.);
#803=DATUM_FEATURE('f2','',#4,.T.);",
    );
    assert_eq!(pmi.tolerances.len(), 2);
    for id in [801, 802, 803] {
        assert!(skipped(&pmi, id), "{id} {:?}", pmi.diagnostics);
    }
    // A long pattern.
    let mut pattern = "\n#800=COMPOSITE_SHAPE_ASPECT('holes','',#4,.T.);\n#801=FLATNESS_TOLERANCE('all','',#710,#800);".to_string();
    for i in 0..2000 {
        let (aspect, usage, member) = (1000 + 3 * i, 1001 + 3 * i, 1002 + 3 * i);
        pattern += &format!(
            "
#{aspect}=SHAPE_ASPECT('','',#4,.T.);
#{usage}=GEOMETRIC_ITEM_SPECIFIC_USAGE('','',#{aspect},#10,#499);
#{member}=SHAPE_ASPECT_RELATIONSHIP('','',#800,#{aspect});"
        );
    }
    let (faces, pmi) = read(&pattern);
    let all = pmi.tolerances.iter().find(|t| t.entity == 801).unwrap();
    assert_eq!(all.face_ids, [faces[7]]);
}

/// Files for scripts/verify-step-dimensions.py, which asks OpenCascade what they say.
#[test]
fn dimension_files_for_another_reader_are_written() {
    use cad_step::{StepDimensionInput, StepDimensionKind as Kind, append_step_requirements};
    let place = StepAssemblyOccurrence {
        definition: 0,
        transform: [
            [1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    };
    let body = brep_core::cylinder(6., 10.).unwrap();
    let doc = StepSharedAssembly::from_placed_solids(vec![body], vec![place]).unwrap();
    let cylinder = export_step_shared_assembly(&doc).unwrap();
    let write = |source: &str, kind, from: usize, to: Option<usize>, deviations| {
        let faces = import_step_v10(source).unwrap().0.1.faces;
        let row = StepDimensionInput {
            kind,
            face_id: faces[from],
            to_face_id: to.map(|i| faces[i]),
            deviations: Some(deviations),
        };
        append_step_requirements(source, &[], &[row], false).map(|copy| copy.source)
    };
    let side = (0..import_step_v10(&cylinder).unwrap().0.1.faces.len())
        .find_map(|i| write(&cylinder, Kind::Diameter, i, None, [-0.1, 0.05]).ok());
    let files = [
        (
            "distance",
            write(BRACKET, Kind::Distance, 6, Some(7), [-0.1, 0.25]).unwrap(),
        ),
        ("diameter", side.unwrap()),
    ];
    let Some(folder) = std::env::var_os("STEP_DIMENSION_OUTPUT") else {
        return;
    };
    let folder = std::path::PathBuf::from(folder);
    std::fs::create_dir_all(&folder).unwrap();
    for (name, text) in files {
        std::fs::write(folder.join(name).with_extension("step"), text).unwrap();
    }
}
