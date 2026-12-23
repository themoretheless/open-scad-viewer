//! A shared definition keeps its placements, colours and group frames through STEP.
use cad_step::step_interchange_v3::{import_step_scene, import_step_v9_with_metadata, import_step_v10};
use cad_step::{
    StepAssemblyGroup, StepAssemblyOccurrence, StepLengthUnit, StepOccurrenceColour, StepSharedAssembly,
    export_nested_step_assembly_in_units,
};

const IDENTITY: [[f64; 4]; 4] = [[1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]];
/// A quarter turn about Z and one about X, each with an offset.
const OUTER: [[f64; 4]; 4] = [[0., -1., 0., 10.], [1., 0., 0., 20.], [0., 0., 1., 30.], [0., 0., 0., 1.]];
const INNER: [[f64; 4]; 4] = [[1., 0., 0., 5.], [0., 0., -1., 0.], [0., 1., 0., -7.], [0., 0., 0., 1.]];
const COPY: [[f64; 4]; 4] = [[0., 0., 1., 100.], [1., 0., 0., 3.], [0., 1., 0., -4.], [0., 0., 0., 1.]];

fn scene(unit: StepLengthUnit) -> String {
    let part = brep_core::cuboid([1., 2., 3.], [11., 22., 33.]).unwrap();
    let occurrences = [IDENTITY, COPY].map(|transform| StepAssemblyOccurrence { definition: 0, transform });
    let assembly = StepSharedAssembly::from_placed_solids(vec![part], occurrences.to_vec()).unwrap();
    let groups = [
        StepAssemblyGroup { name: "Outer", parent: None, placement: OUTER },
        StepAssemblyGroup { name: "Внутри", parent: Some(0), placement: INNER },
        StepAssemblyGroup::at_root("Empty"),
    ];
    let red = StepOccurrenceColour { name: "Red", rgb: [1., 0., 0.] };
    let text = export_nested_step_assembly_in_units(&assembly, &groups, &[Some(1), None], Some(&[None, Some(red)]), unit).unwrap();
    assert!(export_nested_step_assembly_in_units(
        &assembly, &[StepAssemblyGroup { parent: Some(0), ..groups[0] }], &[None, None], None, unit,
    ).is_err());
    text
}

fn box_of(model: &brep_core::Model, body: usize) -> [[f64; 2]; 3] {
    let part = model.isolated_body(body).unwrap();
    std::array::from_fn(|axis| part.vertices.iter().fold([f64::MAX, f64::MIN], |[low, high], vertex| {
        [low.min(vertex.point[axis]), high.max(vertex.point[axis])]
    }))
}

fn close(actual: impl IntoIterator<Item = f64>, expected: impl IntoIterator<Item = f64>) {
    let (actual, expected): (Vec<_>, Vec<_>) = (actual.into_iter().collect(), expected.into_iter().collect());
    assert!(actual.len() == expected.len() && actual.iter().zip(&expected).all(|(a, b)| (a - b).abs() < 1e-9),
        "{actual:?} != {expected:?}");
}

const FIRST: [[f64; 2]; 3] = [[1., 11.], [2., 22.], [3., 33.]];
const SECOND: [[f64; 2]; 3] = [[103., 133.], [4., 14.], [-2., 18.]];

#[test]
fn frames_names_and_colours_of_each_occurrence_survive() {
    for unit in [StepLengthUnit::Millimetre, StepLengthUnit::Inch] {
        let (model, _, _, semantic) = import_step_v9_with_metadata(&scene(unit)).unwrap();
        close(box_of(&model, 0).into_iter().flatten(), FIRST.into_iter().flatten());
        close(box_of(&model, 1).into_iter().flatten(), SECOND.into_iter().flatten());
        let nodes = &semantic.assembly;
        let find = |name: &str| nodes.iter().position(|node| node.name == name).unwrap();
        let (outer, inner, empty) = (find("Outer"), find("Внутри"), find("Empty"));
        assert_eq!((nodes[0].parent, nodes[outer].parent, nodes[inner].parent), (None, Some(0), Some(outer)));
        close(nodes[outer].placement.into_iter().flatten(), OUTER.into_iter().flatten());
        close(nodes[inner].placement.into_iter().flatten(), INNER.into_iter().flatten());
        assert!(nodes[empty].bodies.is_empty() && !nodes.iter().any(|node| node.parent == Some(empty)));
        let [first, second] = [0, 1].map(|body| nodes.iter().find(|node| node.bodies == [body]).unwrap());
        assert_eq!((first.parent, second.parent), (Some(inner), Some(0)));
        assert_eq!(first.product, second.product);
        assert_eq!(first.colour, None);
        assert_eq!(second.colour.map(|c| (c.red, c.green, c.blue)), Some((1., 0., 0.)));
        assert_eq!(semantic.presentation.body_styles, [None, None]);
        assert_eq!(semantic.xde.body_products, [first.product, first.product]);
    }
}

/// Most CAD systems keep the frame of a part in a container linked to its exact shape.
#[test]
fn a_linked_exact_representation_is_placed_once() {
    let text = scene(StepLengthUnit::Millimetre);
    let row = text.lines().find(|line| line.contains("=ADVANCED_BREP_SHAPE_REPRESENTATION(")).unwrap();
    let (id, value) = row.split_once('=').unwrap();
    let context = value.rsplit_once(',').unwrap().1.trim_end_matches(");");
    let linked = text.replace(row, &format!(
        "#90001={value}\n{id}=SHAPE_REPRESENTATION('',(#90002),{context});\n#90002=AXIS2_PLACEMENT_3D('',#90003,$,$);\n\
         #90003=CARTESIAN_POINT('',(0.,0.,0.));\n#90004=SHAPE_REPRESENTATION_RELATIONSHIP('','',{id},#90001);"
    ));
    let (model, _, _) = import_step_v10(&linked).unwrap();
    close(box_of(&model, 0).into_iter().flatten(), FIRST.into_iter().flatten());
    close(box_of(&model, 1).into_iter().flatten(), SECOND.into_iter().flatten());
    let (_, _, _, semantic) = import_step_v9_with_metadata(&linked).unwrap();
    assert_eq!(semantic.assembly.iter().map(|node| node.bodies.len()).sum::<usize>(), 2);
    assert!(semantic.xde.body_products.iter().all(Option::is_some));
}

#[test]
fn other_protocols_keep_the_same_tree() {
    let text = scene(StepLengthUnit::Millimetre);
    let (_, _, _, expected) = import_step_v9_with_metadata(&text).unwrap();
    let schema = text.split("FILE_SCHEMA((").nth(1).unwrap().split("))").next().unwrap();
    for name in ["'AUTOMOTIVE_DESIGN { 1 0 10303 214 1 1 1 1 }'", "'CONFIG_CONTROL_DESIGN'"] {
        let other = text.replace(schema, name);
        assert!(import_step_v9_with_metadata(&other).is_err());
        let (model, _, _, semantic) = import_step_scene(&other).unwrap();
        assert_eq!((model.bodies.len(), semantic.assembly), (2, expected.assembly.clone()));
    }
}
