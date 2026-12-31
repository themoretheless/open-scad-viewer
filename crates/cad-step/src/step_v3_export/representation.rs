use super::*;
use crate::step_interchange_v3::{IDENTITY_PLACEMENT, inverse_rigid, mul};

pub(super) struct RepresentationItems<'a> {
    pub geometry_type: Option<&'static str>,
    pub faces: &'a [usize],
    pub bodies: &'a [usize],
    pub surface_models: &'a [usize],
}

/// Attributes by faces of the written model, which in an assembly holds one body per definition.
pub(super) struct Attributes<'a> {
    pub rows: &'a [StepFaceAttributes],
    pub unit: StepLengthUnit,
    pub model: &'a Model,
    pub stated: Option<&'a StepValidationProperties>,
}

pub(super) fn write_representation(
    w: &mut Writer,
    unit: usize,
    tolerance_mm: f64,
    items: RepresentationItems<'_>,
    semantic: Option<&StepSemanticMetadata>,
    assembly: Option<AssemblyExport<'_>>,
    attributes: Option<Attributes<'_>>,
) -> Result<()> {
    let RepresentationItems {
        geometry_type,
        faces: face_entities,
        bodies: body_entities,
        surface_models,
    } = items;
    let mut contexts = BTreeMap::new();
    let context = context_for(w, &mut contexts, unit, tolerance_mm);
    let definition_context_id = assembly.as_ref().map_or(context, |assembly| {
        context_for(w, &mut contexts, unit, assembly.definition_tolerances[0])
    });
    let mut items = body_entities.to_vec();
    if assembly.is_some() {
        items.truncate(1);
    } else {
        items.extend(surface_models.iter().copied());
    }
    let representation_type = if let Some(kind)=geometry_type {
        kind
    } else if body_entities.is_empty() {
        "MANIFOLD_SURFACE_SHAPE_REPRESENTATION"
    } else {
        "ADVANCED_BREP_SHAPE_REPRESENTATION"
    };
    let representation = w.emit(format!(
        "{representation_type}('',({}),#{definition_context_id})",
        refs_text(&items)
    ));
    let application = w.emit("APPLICATION_CONTEXT('managed model based 3d engineering')".into());
    let product_context = w.emit(format!("PRODUCT_CONTEXT('',#{application},'mechanical')"));
    let authored = semantic.and_then(|semantic| {
        (semantic.xde.products.len() == 1).then(|| semantic.xde.products.values().next().unwrap())
    });

    let product = w.emit(format!(
        "PRODUCT({},{},{},(#{product_context}))",
        quote(authored.map_or("model", |product| product.id.as_str())),
        quote(
            assembly
                .as_ref()
                .and_then(|a| a.names.map(|(_, names)| names[0]))
                .unwrap_or_else(|| authored.map_or("model", |product| product.name.as_str()))
        ),
        quote(authored.map_or("", |product| product.description.as_str())),
    ));
    let formation = w.emit(format!("PRODUCT_DEFINITION_FORMATION('1','',#{product})"));
    let definition_context = w.emit(format!(
        "PRODUCT_DEFINITION_CONTEXT('part definition',#{application},'design')"
    ));
    let definition = w.emit(format!(
        "PRODUCT_DEFINITION('design','',#{formation},#{definition_context})"
    ));
    let shape_name = authored
        .and_then(|product| product.shape_name.as_deref())
        .unwrap_or("");
    let shape = w.emit(format!(
        "PRODUCT_DEFINITION_SHAPE({},'',#{definition})",
        quote(shape_name)
    ));
    w.emit(format!(
        "SHAPE_DEFINITION_REPRESENTATION(#{shape},#{representation})"
    ));
    let mut owners = vec![face_attributes::Owner { shape, representation, context: definition_context_id }];
    if let Some(assembly) = assembly {
        let assembly_product = w.emit(format!(
            "PRODUCT('planet-set',{},'',(#{product_context}))",
            quote(assembly.names.map_or("Planet gear set", |(name, _)| name))
        ));
        let assembly_formation = w.emit(format!(
            "PRODUCT_DEFINITION_FORMATION('1','',#{assembly_product})"
        ));
        let assembly_definition = w.emit(format!(
            "PRODUCT_DEFINITION('design','',#{assembly_formation},#{definition_context})"
        ));
        let assembly_shape = w.emit(format!(
            "PRODUCT_DEFINITION_SHAPE('','',#{assembly_definition})"
        ));
        let origin = w.point(&[0., 0., 0.]);
        let frame = w.emit(format!("AXIS2_PLACEMENT_3D('',#{origin},$,$)"));
        let assembly_rep = w.emit(format!("SHAPE_REPRESENTATION('',(#{frame}),#{context})"));
        w.emit(format!(
            "SHAPE_DEFINITION_REPRESENTATION(#{assembly_shape},#{assembly_rep})"
        ));
        let mut definitions = vec![(representation, definition)];
        for (index, &body) in body_entities.iter().enumerate().skip(1) {
            let product = w.emit(format!(
                "PRODUCT('gear-{index}',{},'',(#{product_context}))",
                assembly.names.map_or_else(
                    || quote(&format!("Gear {index}")),
                    |(_, names)| quote(names[index])
                )
            ));
            let formation = w.emit(format!("PRODUCT_DEFINITION_FORMATION('1','',#{product})"));
            let definition = w.emit(format!(
                "PRODUCT_DEFINITION('design','',#{formation},#{definition_context})"
            ));
            let context = context_for(
                w,
                &mut contexts,
                unit,
                assembly.definition_tolerances[index],
            );
            let representation = w.emit(format!(
                "ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{body}),#{context})"
            ));
            let shape = w.emit(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
            w.emit(format!(
                "SHAPE_DEFINITION_REPRESENTATION(#{shape},#{representation})"
            ));
            definitions.push((representation, definition));
            owners.push(face_attributes::Owner { shape, representation, context });
        }
        let root = AssemblyFrame {
            definition: assembly_definition,
            representation: assembly_rep,
            frame,
            context,
        };
        let group_nodes = write_groups(
            w,
            assembly.groups.map_or(&[][..], |(groups, _)| groups),
            product_context,
            definition_context,
            &root,
        );
        write_placements(
            w,
            &assembly,
            &definitions,
            &group_nodes,
            root,
            body_entities,
        )?;
    }
    for (number, row, attributes) in attributes.iter().flat_map(|a| a.rows.iter().enumerate().map(move |(i, row)| (i, row, a))) {
        let body = attributes.model.bodies.iter().position(|body| {
            let mut shells = std::iter::once(&body.outer_shell).chain(&body.inner_shells);
            shells.any(|&s| attributes.model.shells[s].faces.iter().any(|f| f.face == row.faces[0]))
        });
        // A single product holds all its bodies.
        let owner = if owners.len() == 1 { owners[0] } else { owners[body.unwrap_or(0)] };
        face_attributes::write(w, row, number + 1, owner, (attributes.unit, unit), face_entities);
    }
    if let [owner] = owners[..]
        && let Some(stated) = attributes.as_ref().and_then(|a| a.stated)
    {
        let own_unit = (unit, w.unit.millimetres());
        validation::emit(w, stated, (owner.shape, owner.context), own_unit);
    }
    if let Some(semantic) = semantic {
        crate::step_interchange_v3::step_presentation::emit(
            w,
            &semantic.presentation,
            face_entities,
            body_entities,
            representation,
        )?;
        crate::step_interchange_v3::step_xde::emit(
            w,
            &semantic.xde,
            (definition, shape),
            context,
            (unit, w.unit.millimetres()),
        )?;
    }
    Ok(())
}

fn context_for(
    writer: &mut Writer,
    contexts: &mut BTreeMap<u64, usize>,
    unit: usize,
    tolerance: f64,
) -> usize {
    *contexts.entry(tolerance.to_bits()).or_insert_with(|| {
            let uncertainty = writer.emit(format!(
                "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE({}),#{unit},'distance_accuracy_value','')",
                floats(&[tolerance / writer.unit.millimetres()])
            ));
            writer.emit(format!(
                "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{uncertainty}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{unit}))REPRESENTATION_CONTEXT('','3D'))"
            ))
        })
}

struct AssemblyFrame {
    definition: usize,
    representation: usize,
    frame: usize,
    context: usize,
}

fn write_groups(
    w: &mut Writer,
    groups: &[StepAssemblyGroup<'_>],
    product_context: usize,
    definition_context: usize,
    root: &AssemblyFrame,
) -> Vec<GroupNode> {
    let AssemblyFrame {
        frame, context, ..
    } = root;
    let mut group_nodes: Vec<GroupNode> = Vec::with_capacity(groups.len());
    for (index, StepAssemblyGroup { name, parent, placement }) in groups.iter().enumerate() {
        let top = GroupNode { definition: root.definition, representation: root.representation, world: IDENTITY_PLACEMENT };
        let parent = parent.map_or(top, |parent| group_nodes[parent]);
        let (assembly_definition, assembly_rep) = (parent.definition, parent.representation);
        let product = w.emit(format!(
            "PRODUCT('group-{index}',{},'',(#{product_context}))",
            quote(name)
        ));
        let formation = w.emit(format!("PRODUCT_DEFINITION_FORMATION('1','',#{product})"));
        let definition = w.emit(format!(
            "PRODUCT_DEFINITION('design','',#{formation},#{definition_context})"
        ));
        let shape = w.emit(format!("PRODUCT_DEFINITION_SHAPE('','',#{definition})"));
        let rep = w.emit(format!("SHAPE_REPRESENTATION('',(#{frame}),#{context})"));
        w.emit(format!("SHAPE_DEFINITION_REPRESENTATION(#{shape},#{rep})"));
        let target = if *placement == IDENTITY_PLACEMENT { *frame } else { write_frame(w, *placement) };
        let identity = w.emit(format!(
            "ITEM_DEFINED_TRANSFORMATION('','',#{frame},#{target})"
        ));
        let relation = w.emit(format!("(REPRESENTATION_RELATIONSHIP('','',#{rep},#{assembly_rep})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{identity})SHAPE_REPRESENTATION_RELATIONSHIP())"));
        let usage = w.emit(format!("NEXT_ASSEMBLY_USAGE_OCCURRENCE('group-{index}',{},'',#{assembly_definition},#{definition},$)", quote(name)));
        let usage_shape = w.emit(format!("PRODUCT_DEFINITION_SHAPE('','',#{usage})"));
        w.emit(format!(
            "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{relation},#{usage_shape})"
        ));
        group_nodes.push(GroupNode { definition, representation: rep, world: mul(parent.world, *placement) });
    }
    group_nodes
}

#[derive(Clone, Copy)]
struct GroupNode {
    definition: usize,
    representation: usize,
    world: [[f64; 4]; 4],
}

fn write_frame(w: &mut Writer, matrix: [[f64; 4]; 4]) -> usize {
    let origin = w.point(&[matrix[0][3], matrix[1][3], matrix[2][3]]);
    let [x, z] = [0, 2].map(|column| {
        w.emit(format!("DIRECTION('',({}))", floats(&[0, 1, 2].map(|row| matrix[row][column]))))
    });
    w.emit(format!("AXIS2_PLACEMENT_3D('',#{origin},#{z},#{x})"))
}

fn write_placements(
    w: &mut Writer,
    assembly: &AssemblyExport<'_>,
    definitions: &[(usize, usize)],
    group_nodes: &[GroupNode],
    root: AssemblyFrame,
    body_entities: &[usize],
) -> Result<()> {
    let AssemblyFrame {
        definition: assembly_definition,
        representation: assembly_rep,
        frame,
        context,
    } = root;
    let mut directions = BTreeMap::new();
    for (index, (body, matrix)) in assembly.placements.iter().enumerate() {
        let (representation, definition) = definitions[*body];
        let group = assembly.groups.and_then(|(_, parents)| parents[index]).map(|group| group_nodes[group]);
        let (assembly_definition, assembly_rep) =
            group.map_or((assembly_definition, assembly_rep), |group| (group.definition, group.representation));
        let local = match group {
            Some(group) if group.world != IDENTITY_PLACEMENT => mul(inverse_rigid(group.world), *matrix),
            _ => *matrix,
        };
        let matrix = &local;
        let rigid = crate::step_interchange_v3::is_proper_rigid_placement(*matrix);
        let scales = if rigid {
            [1.; 3]
        } else {
            crate::step_interchange_v3::orthogonal_placement_scales(*matrix).ok_or_else(|| {
                refuse("STEP assembly export requires nonsingular orthogonal placements")
            })?
        };
        let origin = w.point(&[matrix[0][3], matrix[1][3], matrix[2][3]]);
        let mut direction_id = |w: &mut Writer, column: usize| {
            let direction = [0, 1, 2].map(|row| matrix[row][column] / scales[column]);
            *directions
                .entry(direction.map(f64::to_bits))
                .or_insert_with(|| w.emit(format!("DIRECTION('',({}))", floats(&direction))))
        };
        let x = direction_id(w, 0);
        let z = direction_id(w, 2);
        if assembly.colours.is_some() && !rigid {
            return Err(refuse("Styled STEP assemblies require rigid placements"));
        }
        let placement_axis =
            rigid.then(|| w.emit(format!("AXIS2_PLACEMENT_3D('',#{origin},#{z},#{x})")));
        let operator = if let Some(axis) = placement_axis {
            w.emit(format!(
                "ITEM_DEFINED_TRANSFORMATION('','',#{frame},#{axis})"
            ))
        } else {
            let y = direction_id(w, 1);
            let [sx, sy, sz] = scales;
            let (sx, sy, sz) = (floats(&[sx]), floats(&[sy]), floats(&[sz]));
            w.emit(format!(
                "(CARTESIAN_TRANSFORMATION_OPERATOR('',#{x},#{y},#{origin},{sx})CARTESIAN_TRANSFORMATION_OPERATOR_3D(#{z})CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM({sy},{sz})GEOMETRIC_REPRESENTATION_ITEM()REPRESENTATION_ITEM(''))"
            ))
        };
        let relationship = w.emit(format!(
            "(REPRESENTATION_RELATIONSHIP('','',#{representation},#{assembly_rep})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{operator})SHAPE_REPRESENTATION_RELATIONSHIP())"
        ));
        let occurrence = w.emit(format!(
            "NEXT_ASSEMBLY_USAGE_OCCURRENCE('gear-occurrence-{index}','Gear occurrence {index}','',#{assembly_definition},#{definition},$)"
        ));
        let shape = w.emit(format!("PRODUCT_DEFINITION_SHAPE('','',#{occurrence})"));
        w.emit(format!(
            "CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#{relationship},#{shape})"
        ));
        if let (Some(axis), Some(style)) = (
            placement_axis,
            assembly.colours.and_then(|styles| styles[index].as_ref()),
        ) {
            let placement_rep = w.emit(format!("SHAPE_REPRESENTATION('',(#{axis}),#{context})"));
            w.emit(format!(
                "SHAPE_DEFINITION_REPRESENTATION(#{shape},#{placement_rep})"
            ));
            let rgb = w.emit(format!(
                "COLOUR_RGB({},{})",
                quote(style.name),
                floats(&style.rgb)
            ));
            let colour = w.emit(format!("FILL_AREA_STYLE_COLOUR('',#{rgb})"));
            let fill = w.emit(format!("FILL_AREA_STYLE('',(#{colour}))"));
            let surface = w.emit(format!("SURFACE_STYLE_FILL_AREA(#{fill})"));
            let side = w.emit(format!("SURFACE_SIDE_STYLE('',(#{surface}))"));
            let usage = w.emit(format!("SURFACE_STYLE_USAGE(.BOTH.,#{side})"));
            let assignment = w.emit(format!(
                "PRESENTATION_STYLE_BY_CONTEXT((#{usage}),#{placement_rep})"
            ));
            let solid = body_entities[*body];
            let item = w.emit(format!("STYLED_ITEM('',(#{assignment}),#{solid})"));
            w.emit(format!(
                "MECHANICAL_DESIGN_GEOMETRIC_PRESENTATION_REPRESENTATION('',(#{item}),#{context})"
            ));
        }
    }
    Ok(())
}

pub(super) fn quote(value: &str) -> String {
    format!(
        "'{}'",
        crate::step_interchange_v3::step_xde::encode_step_string(value).replace('\'', "''")
    )
}
