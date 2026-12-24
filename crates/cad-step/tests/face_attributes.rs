//! Attributes of groups of faces are written with each definition in the unit of the file.
use cad_step::{
    StepAssemblyOccurrence, StepFaceAttributes, StepLengthUnit, StepSharedAssembly,
    export_step_shared_assembly_in_units, export_step_v9_with_attributes, import_step_v9,
    import_step_v10_with_pmi, step_pmi::PmiAttributeValue,
};

fn thread(faces: &[usize]) -> StepFaceAttributes {
    StepFaceAttributes {
        faces: faces.to_vec(),
        name: "M8\u{d7}1.25".into(),
        texts: vec![("Thread".into(), "M8\u{d7}1.25".into())],
        lengths_mm: vec![("Thread length".into(), 12.7)],
    }
}
/// The entity that a line starting with `start` defines, and the text after its opening bracket.
fn entity<'a>(text: &'a str, start: &str) -> (&'a str, &'a str) {
    let line = text.lines().find(|l| l.split_once('=').is_some_and(|(_, v)| v.starts_with(start)));
    let (id, value) = line.unwrap_or_else(|| panic!("no {start}")).split_once('=').unwrap();
    (id, &value[start.len()..])
}

#[test]
fn a_body_carries_named_values_of_its_faces() {
    let body = brep_core::cuboid([0.; 3], [10., 20., 30.]).unwrap();
    let (text, _, _) =
        export_step_v9_with_attributes(&body, StepLengthUnit::Inch, false, &[thread(&[1, 3]), thread(&[4])]).unwrap();
    assert_eq!(text.matches("=GENERAL_PROPERTY(").count(), 4);
    assert_eq!(text.matches("SET_REPRESENTATION_ITEM(#").count(), 1);
    assert_eq!(text.matches("=GEOMETRIC_ITEM_SPECIFIC_USAGE(").count(), 1);
    assert!(entity(&text, "MEASURE_REPRESENTATION_ITEM('Thread length',LENGTH_MEASURE(").1.starts_with("5.0"));
    let (shape, _) = entity(&text, "PRODUCT_DEFINITION_SHAPE(");
    assert!(entity(&text, "SHAPE_ASPECT(").1.contains(&format!("{shape},.T.")));
    // The file still reads as the same body.
    assert_eq!(import_step_v9(&text).unwrap().0.faces.len(), 6);
    for bad in [thread(&[]), thread(&[6]), thread(&[1, 1]), StepFaceAttributes { name: String::new(), ..thread(&[1]) }] {
        assert!(export_step_v9_with_attributes(&body, StepLengthUnit::Inch, false, &[bad]).is_err());
    }
}

#[test]
fn a_shared_definition_keeps_the_faces_of_its_own() {
    let parts = [[10., 20., 30.], [1., 2., 3.]].map(|top| brep_core::cuboid([0.; 3], top).unwrap());
    let transform = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]];
    let occurrences = vec![0, 1, 1].into_iter().map(|definition| StepAssemblyOccurrence { definition, transform });
    let mut assembly = StepSharedAssembly::from_placed_solids(parts.to_vec(), occurrences.collect()).unwrap();
    assembly.set_face_attributes(1, vec![thread(&[2])]).unwrap();
    assert!(assembly.set_face_attributes(1, vec![thread(&[6])]).is_err());
    let text = export_step_shared_assembly_in_units(&assembly, StepLengthUnit::Millimetre).unwrap();
    // The ninth face of the file is the third one of the second part.
    let faces: Vec<_> = text.lines().filter(|l| l.contains("=ADVANCED_FACE(")).map(|l| l.split_once('=').unwrap().0).collect();
    let usage = entity(&text, "GEOMETRIC_ITEM_SPECIFIC_USAGE('','',").1;
    assert!(usage.ends_with(&format!(",{});", faces[8])), "{usage}");
    // Its representation is the one that holds the second solid.
    let solid = text.lines().filter(|l| l.contains("=MANIFOLD_SOLID_BREP(")).nth(1).unwrap().split_once('=').unwrap().0;
    let representation = usage.split(',').nth(1).unwrap();
    let line = text.lines().find(|l| l.starts_with(&format!("{representation}="))).unwrap();
    assert!(line.contains(&format!("({solid})")), "{line}");
}

#[test]
fn the_reader_returns_the_attributes_with_their_faces() {
    let body = brep_core::cuboid([0.; 3], [10., 20., 30.]).unwrap();
    let rows = [thread(&[1, 3]), thread(&[4])];
    let (text, _, _) = export_step_v9_with_attributes(&body, StepLengthUnit::Inch, false, &rows).unwrap();
    let read = |text: &str| import_step_v10_with_pmi(text).map(|r| (r.model, r.pmi.unwrap())).unwrap();
    let (model, pmi) = read(&text);
    assert!(pmi.diagnostics.is_empty(), "{:?}", pmi.diagnostics);
    assert_eq!(pmi.shape_aspects.len(), 2);
    for (aspect, row) in pmi.shape_aspects.iter().zip(&rows) {
        assert_eq!(aspect.name, row.name);
        let mut faces: Vec<_> = row.faces.iter().map(|&face| model.1.faces[face]).collect();
        faces.sort();
        assert_eq!(aspect.candidate_face_ids, faces);
        let [designation, length] = &aspect.attributes[..] else { panic!("{:?}", aspect.attributes) };
        assert_eq!(designation.value, PmiAttributeValue::Text(row.texts[0].1.clone()));
        assert_eq!(length.name, "Thread length");
        assert!(matches!(length.value, PmiAttributeValue::LengthMm(mm) if (mm - 12.7).abs() < 1e-12));
    }
    // A value of another kind is named, not dropped or guessed.
    let (_, pmi) = read(&text.replace("LENGTH_MEASURE(5.0", "RATIO_MEASURE(5.0"));
    assert_eq!(pmi.diagnostics.len(), 2);
    assert!(pmi.diagnostics[0].message.contains("Thread length"));
    // Without its general property a value is not a user-defined attribute.
    let kept: Vec<_> = text.lines().filter(|l| !l.contains("GENERAL_PROPERTY_ASSOCIATION")).collect();
    let (_, pmi) = read(&kept.join("\n"));
    assert!(pmi.shape_aspects.iter().all(|a| a.attributes.is_empty()));
}
