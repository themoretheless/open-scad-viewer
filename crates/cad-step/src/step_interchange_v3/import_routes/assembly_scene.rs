//! The authored product tree with the model bodies each occurrence places.
use super::*;
use crate::step_interchange_v3::step_xde::{decode_step_string, product_graph};
use crate::step_part21::string_value;

/// The definition bodies of one occurrence and the model body where they start.
pub(super) struct PlacedBodies {
    path: Vec<usize>,
    bodies: Vec<usize>,
    first: usize,
    /// Another occurrence already brought these bodies into the model.
    repeated: bool,
}

/// `owners` names, for each occurrence, the one whose bodies the model holds.
pub(super) fn place(occurrences: &[RepresentationOccurrence], owners: &[usize]) -> Vec<PlacedBodies> {
    let mut starts = Vec::with_capacity(occurrences.len());
    let mut count = 0;
    occurrences.iter().zip(owners).enumerate().map(|(index, (item, &owner))| {
        let repeated = owner != index;
        let first = if repeated { starts[owner] } else { count };
        starts.push(first);
        if !repeated { count += item.bodies.len(); }
        PlacedBodies { path: item.path.clone(), bodies: item.bodies.clone(), first, repeated }
    }).collect()
}

/// The product and its label written by `NEXT_ASSEMBLY_USAGE_OCCURRENCE`.
fn labels(entities: &BTreeMap<usize, Entity>, shape: usize) -> Result<(String, String, usize)> {
    let (_, shape_args) = call(entities, shape)?;
    let usage = one_ref(&shape_args[2], "occurrence usage")?;
    let (_, args) = call(entities, usage)?;
    Ok((
        decode_step_string(string_value(&args[0], "occurrence id")?)?,
        decode_step_string(string_value(&args[1], "occurrence name")?)?,
        one_ref(&args[4], "child definition")?,
    ))
}

pub(super) fn read(
    entities: &BTreeMap<usize, Entity>,
    selected: &[usize],
    placed: &[PlacedBodies],
    map: &TopologyMapping,
) -> Result<Vec<StepAssemblyNode>> {
    let nodes = assembly_occurrences::assembly_nodes(entities, selected)?;
    if nodes.is_empty() {
        return Ok(Vec::new());
    }
    let mut model_bodies: Vec<_> =
        map.iter().filter(|(kind, _, _)| *kind == TopoKind::Body).map(|&(_, index, entity)| (index, entity)).collect();
    model_bodies.sort_unstable();
    // Surface models are shells without a body, so the counts can differ.
    if !model_bodies.iter().map(|body| body.1).eq(placed.iter().filter(|item| !item.repeated).flat_map(|item| item.bodies.iter().copied())) {
        return Ok(Vec::new());
    }
    let (definition_product, shape_product, _) = product_graph(entities)?;
    let root_product = entities.values().find_map(|entity| match &entity.value {
        Value::Call(kind, args) if kind == "SHAPE_DEFINITION_REPRESENTATION" => match args.as_slice() {
            [Value::Ref(shape), Value::Ref(rep)] if *rep == nodes[0].path[0] => shape_product.get(shape).copied(),
            _ => None,
        },
        _ => None,
    });
    // A style outside this profile must not hide the tree itself.
    let (shapes, colours) = contextual_colours(entities).unwrap_or_default();
    let occurrence_shapes: BTreeMap<_, _> = entities.values().filter_map(|entity| match &entity.value {
        Value::Call(kind, args) if kind == "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION" => match args.as_slice() {
            [Value::Ref(relation), Value::Ref(shape)] => Some((*relation, *shape)),
            _ => None,
        },
        _ => None,
    }).collect();
    let mut result = Vec::with_capacity(nodes.len());
    for node in &nodes {
        let relation = node.path.len().checked_sub(2).map(|index| node.path[index]);
        let (id, name, product) = match relation.and_then(|relation| occurrence_shapes.get(&relation)) {
            Some(&shape) => {
                let (id, name, definition) = labels(entities, shape)?;
                (id, name, definition_product.get(&definition).copied())
            }
            None => (String::new(), String::new(), root_product),
        };
        result.push(StepAssemblyNode {
            parent: node.parent, product, id, name, placement: node.placement, bodies: Vec::new(), repeated: false, colour: None,
        });
    }
    let by_path: BTreeMap<&[usize], usize> =
        nodes.iter().enumerate().map(|(index, node)| (node.path.as_slice(), index)).collect();
    for PlacedBodies { path, bodies, first, repeated } in placed {
        // An exact representation linked to the product container extends its path.
        let owner = (1..=path.len()).rev().step_by(2).find_map(|length| by_path.get(&path[..length]).copied());
        let Some(owner) = owner else { return Ok(Vec::new()) };
        result[owner].bodies.extend(*first..first + bodies.len());
        result[owner].repeated |= *repeated;
        if let Some(&relation) = nodes[owner].path.iter().rev().nth(1)
            && let Some(shape) = shapes.get(&relation)
        {
            let mut styles = bodies.iter().map(|body| colours.get(&(*shape, *body)).copied());
            let style = styles.next().flatten();
            if let Some([red, green, blue]) = style && styles.all(|other| other == style) {
                result[owner].colour = Some(StepColour::new(red, green, blue)?);
            }
        }
    }
    Ok(result)
}
