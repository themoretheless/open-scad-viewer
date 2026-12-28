//! An assembly opened with each repeated part built once.
use cad_step::{
    StepAssemblyOccurrence, StepOccurrenceColour, StepSharedAssembly, export_named_styled_step_assembly,
    export_step_shared_assembly, import_step_geometry,
    import_step_geometry_with_scene, import_step_shared_scene,
};

fn grid(count: usize) -> String {
    let parts = vec![
        brep_core::cuboid([0.; 3], [2., 2., 2.]).unwrap(),
        brep_core::cuboid([0.; 3], [1., 3., 2.]).unwrap(),
    ];
    let occurrences = (0..count)
        .map(|i| StepAssemblyOccurrence {
            definition: i % 2,
            transform: [
                [1., 0., 0., (i % 30) as f64 * 5.],
                [0., 1., 0., (i / 30) as f64 * 5.],
                [0., 0., 1., 0.],
                [0., 0., 0., 1.],
            ],
        })
        .collect();
    export_step_shared_assembly(&StepSharedAssembly::from_placed_solids(parts, occurrences).unwrap()).unwrap()
}

#[test]
fn repeated_parts_are_built_once_and_named_by_every_occurrence() {
    let text = grid(6);
    let (expanded, tree) = import_step_geometry_with_scene(&text).unwrap();
    let (shared, shared_tree, _) = import_step_shared_scene(&text).unwrap();
    let (tree, shared_tree) = (tree.unwrap().assembly, shared_tree.unwrap().assembly);
    assert_eq!((expanded.model.bodies.len(), shared.model.bodies.len()), (6, 2));
    assert_eq!(shared.model.faces.len(), 12);
    assert_eq!(tree.len(), shared_tree.len());
    let mut uses = [0; 2];
    for (full, once) in tree.iter().zip(&shared_tree) {
        assert_eq!((full.parent, full.product, full.placement), (once.parent, once.product, once.placement));
        assert_eq!((&full.id, &full.name), (&once.id, &once.name));
        assert_eq!(full.bodies.len(), once.bodies.len());
        for (&body, &part) in full.bodies.iter().zip(&once.bodies) {
            assert_eq!(part, body % 2);
            uses[part] += 1;
            // The part stands where the occurrence that is not marked as repeated places it.
            assert!(!full.repeated);
            assert_eq!(once.repeated, body >= 2);
        }
    }
    assert_eq!(uses, [3, 3]);
}

#[test]
fn an_assembly_beyond_the_model_limit_opens_by_its_parts() {
    let text = grid(700);
    assert_eq!(import_step_geometry(&text).err().unwrap().code, "BREP_RESOURCE_LIMIT");
    let (shared, tree, _) = import_step_shared_scene(&text).unwrap();
    assert_eq!(shared.model.bodies.len(), 2);
    assert_eq!(tree.unwrap().assembly.iter().map(|node| node.bodies.len()).sum::<usize>(), 700);
}

#[test]
fn a_colour_of_one_occurrence_stays_with_it() {
    let text = grid(4);
    let assembly = cad_step::import_named_step_assembly(&text).unwrap();
    let red = |on: bool| on.then_some(StepOccurrenceColour { name: "", rgb: [1., 0., 0.] });
    let text = export_named_styled_step_assembly(&assembly, &[], &[None; 4], &[red(false), red(false), red(true), red(false)])
        .unwrap();
    let (shared, tree, _) = import_step_shared_scene(&text).unwrap();
    assert_eq!(shared.model.bodies.len(), 2);
    let tree = tree.unwrap();
    assert!((0..2).all(|body| tree.presentation.body_style(body).is_none()));
    let coloured: Vec<_> = tree.assembly.iter().filter(|node| node.colour.is_some()).collect();
    assert_eq!(coloured.len(), 1);
    assert!(coloured[0].repeated);
}

#[test]
fn a_copy_of_a_large_assembly_takes_tolerances_of_every_part() {
    use cad_step::{
        StepDatumInput, StepToleranceInput, append_step_tolerances, step_pmi::GeometricToleranceKind as Kind,
    };
    let text = grid(700);
    let (before, _, _) = import_step_shared_scene(&text).unwrap();
    let faces = &before.model.1.faces;
    let flat = |face: usize| StepToleranceInput {
        name: format!("flat {face}"),
        kind: Kind::Flatness,
        magnitude_mm: 0.02,
        face_id: faces[face],
        datums: vec![],
    };
    // Both parts have a datum A of their own.
    let parallel = |face: usize, datum: usize| StepToleranceInput {
        kind: Kind::Parallelism,
        datums: vec![StepDatumInput { label: "A".into(), face_id: faces[datum] }],
        ..flat(face)
    };
    let changes = [flat(0), parallel(1, 0), flat(8), parallel(7, 6)];
    let copy = append_step_tolerances(&text, &changes, true).unwrap();
    assert_eq!(copy.pmi.tolerances.len(), 4);
    assert_eq!(copy.pmi.datum_features.len(), 2);
    let (after, tree, pmi) = import_step_shared_scene(&copy.source).unwrap();
    assert_eq!(after.model, before.model);
    assert_eq!(pmi.unwrap(), copy.pmi);
    assert_eq!(tree.unwrap().assembly.iter().map(|node| node.bodies.len()).sum::<usize>(), 700);
    for line in text.lines().filter(|l| l.starts_with('#')) {
        assert!(copy.source.contains(line), "{line}");
    }
    // A second copy continues the datums of the first one.
    let again = append_step_tolerances(&copy.source, &[parallel(2, 0)], true).unwrap();
    assert_eq!(again.pmi.datum_features.len(), 2);
    let refusal = |change| append_step_tolerances(&copy.source, &[change], true).err().unwrap().message;
    assert!(refusal(parallel(1, 6)).contains("same part"));
    assert!(refusal(parallel(1, 2)).contains("another face"));
}
