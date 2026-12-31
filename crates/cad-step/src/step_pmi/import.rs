//! AP242 semantic GD&T and its deliberately separate graphic presentation.

use super::*;
use crate::step_part21::{Entity, Value, call, components, list, number, one_ref, parse, refs};
use brep_core::TopoId;
use std::collections::{BTreeMap, BTreeSet};

const MAX_PMI_DEPTH: usize = 64;
const FOR_DATUM_TARGET: &str = "FEATURE_FOR_DATUM_TARGET_RELATIONSHIP";

/// The faces that an aspect stands for, never an empty list.
type AspectFaces = BTreeMap<usize, Vec<TopoId>>;

fn semantic_error(kind: PmiErrorKind, entity: usize, message: impl Into<String>) -> PmiError {
    PmiError::new(kind, Some(entity), message)
}

fn parse_error(error: nurbs_core::Error) -> PmiError {
    PmiError::new(PmiErrorKind::MalformedPart21, None, error.message)
}

fn text(value: &Value, entity: usize, what: &str) -> PmiResult<String> {
    match value {
        Value::String(s) => crate::step_interchange_v3::step_xde::decode_step_string(s)
            .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, entity, e.message)),
        Value::Omitted | Value::Derived => Ok(String::new()),
        _ => Err(semantic_error(
            PmiErrorKind::MalformedSemantic,
            entity,
            format!("{what} must be a string or $"),
        )),
    }
}

fn direct_refs(value: &Value) -> BTreeSet<usize> {
    let mut out = Vec::new();
    refs(value, &mut out);
    out.into_iter().collect()
}

fn is_shape_aspect_type(name: &str) -> bool {
    matches!(
        name,
        "SHAPE_ASPECT"
            | "DATUM"
            | "DATUM_FEATURE"
            | "COMPOSITE_SHAPE_ASPECT"
            | "COMPOSITE_GROUP_SHAPE_ASPECT"
            | "ALL_AROUND_SHAPE_ASPECT"
            | "BETWEEN_SHAPE_ASPECT"
            | "CONTINUOUS_SHAPE_ASPECT"
            | "DATUM_TARGET"
            | "PLACED_DATUM_TARGET_FEATURE"
            | "DATUM_SYSTEM"
            | "DERIVED_SHAPE_ASPECT"
            | "CENTRE_OF_SYMMETRY"
            | "SYMMETRIC_SHAPE_ASPECT"
            | "GEOMETRIC_CONTACT"
            | "GEOMETRIC_ALIGNMENT"
            | "GEOMETRIC_INTERSECTION"
            | "PARALLEL_OFFSET"
            | "PERPENDICULAR_TO"
            | "TANGENT"
            | "EXTENSION"
            | "APEX"
            | "TOLERANCE_ZONE"
            | "TOLERANCE_ZONE_WITH_DATUM"
            | "DEFAULT_MODEL_GEOMETRIC_VIEW"
            | "DIMENSIONAL_SIZE_WITH_DATUM_FEATURE"
            | "DIMENSIONAL_LOCATION_WITH_DATUM_FEATURE"
    )
}

mod attributes;
pub(crate) mod binding;
mod magnitude;

mod datums;
mod dimensions;
use datums::{features, tolerance_datums};
mod lines;
use lines::imported_presentation;

/// Imports semantic PMI independently of geometry construction.
///
/// `face_entities` must be the geometry importer's exact STEP entity map.
/// Missing or ambiguous bindings needed by a tolerance/datum are hard errors;
/// unrelated product-level shape aspects are allowed to remain unbound.
pub fn import_step_pmi(
    source: &str,
    face_entities: &BTreeMap<usize, TopoId>,
) -> PmiResult<StepPmiModel> {
    let entities = parse(source).map_err(parse_error)?;
    let faces = face_entities
        .iter()
        .map(|(&id, &topo)| (id, BTreeSet::from([topo])))
        .collect();
    import_parsed_pmi(&entities, &faces, Reading::Strict)
}

/// What becomes of an item whose meaning or whose face is not clear.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Reading {
    /// It refuses the whole file. Every item has one face.
    Strict,
    /// It is named and left out, the others are read. An item may have several faces.
    Lenient,
}

impl Reading {
    fn keep<T>(self, model: &mut StepPmiModel, item: PmiResult<T>) -> PmiResult<Option<T>> {
        match item {
            Ok(item) => Ok(Some(item)),
            Err(e) if self == Self::Strict => Err(e),
            Err(e) => {
                model.diagnostics.push(PmiDiagnostic {
                    kind: PmiDiagnosticKind::Skipped,
                    entity: e.entity,
                    message: e.message,
                });
                Ok(None)
            }
        }
    }
}

pub(crate) fn import_parsed_pmi(
    entities: &BTreeMap<usize, Entity>,
    face_entities: &binding::Faces,
    reading: Reading,
) -> PmiResult<StepPmiModel> {
    let mut model = StepPmiModel::default();
    let mut aspect_ids = BTreeSet::new();
    // Datum targets and the areas that they lie on.
    let mut areas = Vec::new();
    for &id in entities.keys() {
        let parts = components(entities, id)
            .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, id, e.message))?;
        if parts.iter().any(|(ty, _)| is_shape_aspect_type(ty)) {
            aspect_ids.insert(id);
        }
    }

    for &id in entities.keys() {
        let parts = components(entities, id)
            .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, id, e.message))?;
        // A location in the long form is a relationship too, but no membership.
        if parts.iter().any(|(ty, _)| dimensions::is_location(ty)) {
            continue;
        }
        if let Some((_, args)) = parts.iter().find(|(ty, _)| {
            *ty == "SHAPE_ASPECT_RELATIONSHIP"
                || reading == Reading::Lenient
                    && matches!(*ty, "SHAPE_ASPECT_DERIVING_RELATIONSHIP" | FOR_DATUM_TARGET)
        }) {
            let read = relationship(args, id, &aspect_ids);
            if let Some(relationship) = reading.keep(&mut model, read)? {
                if parts.iter().any(|(ty, _)| *ty == FOR_DATUM_TARGET) {
                    areas.push((relationship.related, relationship.relating));
                }
                model.shape_aspect_relationships.push(relationship);
            }
        }
    }

    let mut index = binding::Index::build(
        entities,
        &aspect_ids,
        &model.shape_aspect_relationships,
        face_entities,
        reading,
    )?;
    let whole_part = if reading == Reading::Lenient {
        binding::lone_part(entities, face_entities)
    } else {
        None
    };
    model.diagnostics.append(&mut index.skipped);
    let attributes::Collected {
        mut attributes,
        unread,
    } = {
        let read = attributes::collect(entities, &aspect_ids);
        reading.keep(&mut model, read)?.unwrap_or_default()
    };
    // The faces that an aspect or its members name, for a file that is read item by item.
    let mut groups = match reading {
        Reading::Strict => AspectFaces::new(),
        Reading::Lenient => index.groups(&aspect_ids, &areas)?,
    };
    model
        .diagnostics
        .extend(unread.into_iter().map(|(entity, name)| PmiDiagnostic {
            kind: PmiDiagnosticKind::UnreadAttribute,
            entity: Some(entity),
            message: format!(
                "The value of the attribute \"{name}\" is not text, a number or a length"
            ),
        }));
    for &aspect in &aspect_ids {
        let parts = components(entities, aspect)
            .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, aspect, e.message))?;
        let (_, args) = parts
            .iter()
            .find(|(ty, _)| is_shape_aspect_type(ty))
            .expect("aspect_ids only holds entities with a shape-aspect component");
        let binding::Targets {
            related: related_aspects,
            faces: candidate_face_ids,
            unique: face_id,
            incomplete,
        } = index.resolve(aspect, groups.get(&aspect), reading)?;
        let attributes = attributes.remove(&aspect).unwrap_or_default();
        if let Some(face) = face_id {
            model.shape_aspect_to_face.insert(aspect, face);
        // Attributes describe a group of faces by design.
        } else if !candidate_face_ids.is_empty()
            && (incomplete || attributes.is_empty() && reading == Reading::Strict)
        {
            model.diagnostics.push(PmiDiagnostic {
                kind: PmiDiagnosticKind::AmbiguousFaceBinding,
                entity: Some(aspect),
                message: "shape_aspect includes multiple or unresolved targets".into(),
            });
        }
        let mut word = |v: Option<&Value>, what: &str| {
            let read = v.map_or(Ok(String::new()), |v| text(v, aspect, what));
            Ok(reading.keep(&mut model, read)?.unwrap_or_default())
        };
        let name = word(args.first(), "shape_aspect name")?;
        let description = word(args.get(1), "shape_aspect description")?;
        model.shape_aspects.push(ShapeAspect {
            entity: aspect,
            name,
            description,
            face_id,
            candidate_face_ids,
            related_aspects,
            attributes,
        });
    }

    if reading == Reading::Strict {
        let one = |(&aspect, &face): (&usize, &TopoId)| (aspect, vec![face]);
        groups = model.shape_aspect_to_face.iter().map(one).collect();
    }
    let mut faces = groups;
    let mut room = MAX_ITEM_FACES;
    let datum_features = features(entities, &aspect_ids, &mut model, &mut faces, reading)?;
    for &id in entities.keys() {
        let parts = components(entities, id)
            .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, id, e.message))?;
        let read = tolerance(
            entities,
            id,
            &parts,
            &mut model,
            (&index, &faces, &datum_features, whole_part.as_deref()),
            reading,
        );
        if let Some(Some(tolerance)) = reading.keep(&mut model, read)? {
            debit_faces(&mut room, tolerance.face_ids.len())?;
            model.tolerances.push(tolerance);
        }
    }

    if reading == Reading::Lenient {
        dimensions::dimensions(entities, &mut model, &faces, &mut room)?;
    }
    let picture = attach_presentation(entities, &mut model);
    reading.keep(&mut model, picture)?;
    model.validate()?;
    Ok(model)
}

fn relationship(
    args: &[Value],
    id: usize,
    aspects: &BTreeSet<usize>,
) -> PmiResult<ShapeAspectRelationship> {
    let malformed = |message: &str| semantic_error(PmiErrorKind::MalformedSemantic, id, message);
    let [name, description, relating, related] = args else {
        return Err(malformed(
            "SHAPE_ASPECT_RELATIONSHIP requires four arguments",
        ));
    };
    let relating = one_ref(relating, "relating shape_aspect").map_err(|e| malformed(&e.message))?;
    let related = one_ref(related, "related shape_aspect").map_err(|e| malformed(&e.message))?;
    if !aspects.contains(&relating) || !aspects.contains(&related) {
        return Err(malformed(
            "shape_aspect relationship endpoint is not a shape_aspect",
        ));
    }
    Ok(ShapeAspectRelationship {
        entity: id,
        name: text(name, id, "relationship name")?,
        description: text(description, id, "relationship description")?,
        relating,
        related,
    })
}

/// A tolerance of a size stands for the feature that has the size.
fn toleranced_aspect(entities: &BTreeMap<usize, Entity>, target: usize) -> usize {
    let parts = components(entities, target).unwrap_or_default();
    let size = parts
        .iter()
        .find(|(ty, args)| *ty == "DIMENSIONAL_SIZE" && args.len() == 2);
    size.and_then(|(_, args)| one_ref(&args[0], "sized shape_aspect").ok())
        .unwrap_or(target)
}

type Bound<'a> = (
    &'a binding::Index,
    &'a AspectFaces,
    &'a BTreeMap<usize, usize>,
    Option<&'a [TopoId]>,
);

/// The faces that all tolerances and dimensions of a file may name together.
const MAX_ITEM_FACES: usize = 1_000_000;

fn debit_faces(room: &mut usize, n: usize) -> PmiResult<()> {
    *room = room.checked_sub(n).ok_or_else(|| {
        let message = "The tolerances of the STEP file name too many faces";
        PmiError::new(PmiErrorKind::MalformedSemantic, None, message)
    })?;
    Ok(())
}

/// One geometric tolerance, or `None` for an entity of another kind.
fn tolerance(
    entities: &BTreeMap<usize, Entity>,
    id: usize,
    parts: &[(&str, &[Value])],
    model: &mut StepPmiModel,
    (index, faces, datum_features, whole_part): Bound<'_>,
    reading: Reading,
) -> PmiResult<Option<GeometricTolerance>> {
    let tolerance_part = parts
        .iter()
        .find(|(ty, _)| GeometricToleranceKind::from_step(ty).is_some());
    let kinds = parts
        .iter()
        .filter(|(ty, _)| GeometricToleranceKind::from_step(ty).is_some());
    let further = parts.iter().map(|(ty, _)| *ty).find(|ty| {
        matches!(
            *ty,
            "UNEQUALLY_DISPOSED_GEOMETRIC_TOLERANCE" | "MODIFIED_GEOMETRIC_TOLERANCE"
        ) || ty.starts_with("GEOMETRIC_TOLERANCE_WITH_")
            && !matches!(
                *ty,
                "GEOMETRIC_TOLERANCE_WITH_MODIFIERS" | "GEOMETRIC_TOLERANCE_WITH_DATUM_REFERENCE"
            )
    });
    if kinds.count() > 1 || further.is_some() && reading == Reading::Strict {
        return Err(semantic_error(
            PmiErrorKind::UnsupportedEntity,
            id,
            "Compound or specialized geometric tolerance requires additional semantics",
        ));
    }
    if let Some(part) = further {
        model.diagnostics.push(PmiDiagnostic {
            kind: PmiDiagnosticKind::Skipped,
            entity: Some(id),
            message: format!("{part} of this tolerance is not read"),
        });
    }
    let Some((kind_name, _)) = tolerance_part else {
        let kinded = |ty: &str| {
            ty == "GEOMETRIC_TOLERANCE"
                || reading == Reading::Lenient && ty.starts_with("GEOMETRIC_TOLERANCE_WITH_")
        };
        if parts.iter().any(|(ty, _)| kinded(ty)) {
            return Err(semantic_error(
                PmiErrorKind::UnsupportedEntity,
                id,
                "generic or unsupported geometric_tolerance subtype",
            ));
        }
        return Ok(None);
    };
    let kind = GeometricToleranceKind::from_step(kind_name)
        .expect("tolerance_part was selected by from_step(..).is_some()");
    let (_, args) = parts
        .iter()
        .find(|(ty, _)| *ty == "GEOMETRIC_TOLERANCE")
        .or_else(|| parts.iter().find(|(ty, _)| *ty == *kind_name))
        .ok_or_else(|| {
            semantic_error(
                PmiErrorKind::MalformedSemantic,
                id,
                "geometric tolerance subtype lacks GEOMETRIC_TOLERANCE component",
            )
        })?;
    let simple = parts.len() == 1 && kind.requires_datums();
    if args.len() != if simple { 5 } else { 4 } {
        return Err(semantic_error(
            PmiErrorKind::MalformedSemantic,
            id,
            "Incorrect geometric tolerance attribute count",
        ));
    }
    let shape_aspect = one_ref(&args[3], "toleranced shape_aspect")
        .map_err(|e| semantic_error(PmiErrorKind::MalformedSemantic, id, e.message))?;
    let shape_aspect = toleranced_aspect(entities, shape_aspect);
    let whole = || {
        let part = components(entities, shape_aspect).is_ok_and(|parts| {
            parts
                .iter()
                .any(|(ty, _)| *ty == "PRODUCT_DEFINITION_SHAPE")
        });
        whole_part.filter(|_| part).map(<[_]>::to_vec)
    };
    let face_ids = faces
        .get(&shape_aspect)
        .cloned()
        .or_else(whole)
        .ok_or_else(|| {
            semantic_error(
                PmiErrorKind::DanglingFace,
                id,
                format!(
                    "toleranced shape_aspect #{shape_aspect} has no unique persistent face binding"
                ),
            )
        })?;
    let (magnitude, factor) = magnitude::millimetres(entities, &args[2], id)?;
    if let Some(units) = index.scale(shape_aspect)
        && (factor - units).abs() > 8. * f64::EPSILON * factor.max(units)
    {
        model.diagnostics.push(PmiDiagnostic{
            kind:PmiDiagnosticKind::ToleranceUnitDiffers,entity:Some(id),
            message: format!("Tolerance #{id} uses {factor} mm per unit. The representation uses {units} mm per unit. Verify the converted value of {magnitude} mm.")
        })
    }
    if !magnitude.is_finite() || magnitude < 0.0 {
        return Err(semantic_error(
            PmiErrorKind::MalformedSemantic,
            id,
            "tolerance magnitude must be finite and nonnegative",
        ));
    }
    let modifiers = parts
        .iter()
        .find(|(ty, _)| *ty == "GEOMETRIC_TOLERANCE_WITH_MODIFIERS")
        .map_or(Ok(Vec::new()), |(_, args)| {
            args.first()
                .map_or(Ok(Vec::new()), |v| PmiModifier::parse(v, id))
        })?;
    let datum_field = if simple {
        args.get(4)
    } else {
        parts
            .iter()
            .find(|(ty, _)| *ty == "GEOMETRIC_TOLERANCE_WITH_DATUM_REFERENCE")
            .and_then(|(_, fields)| fields.first())
    };
    let datum_references = datum_field.map_or(Ok(Vec::new()), |v| {
        tolerance_datums(entities, v, faces, datum_features, id, reading)
    })?;
    if (kind.requires_datums() && datum_references.is_empty())
        || (kind.excludes_datums() && datum_field.is_some())
    {
        return Err(semantic_error(
            PmiErrorKind::MalformedSemantic,
            id,
            "Incompatible geometric tolerance and datum references",
        ));
    }
    Ok(Some(GeometricTolerance {
        entity: id,
        name: text(&args[0], id, "tolerance name")?,
        description: text(&args[1], id, "tolerance description")?,
        kind,
        magnitude,
        shape_aspect,
        face_id: face_ids[0],
        face_ids,
        modifiers,
        datum_references,
    }))
}

fn attach_presentation(
    entities: &BTreeMap<usize, Entity>,
    model: &mut StepPmiModel,
) -> PmiResult<()> {
    let (polylines, presentation_roots) = imported_presentation(entities)?;
    model.presentation_polylines = polylines;
    if model.tolerances.is_empty()
        && model.datum_features.is_empty()
        && model.dimensions.is_empty()
        && (!model.presentation_polylines.is_empty() || !presentation_roots.is_empty())
    {
        model.diagnostics.push(PmiDiagnostic {
            kind: PmiDiagnosticKind::PresentationOnly,
            entity: None,
            message: "PMI is a picture only: no machine-readable semantic GD&T was imported".into(),
        });
    }
    for line in &model.presentation_polylines {
        if line.semantic_entity.is_none() && !model.tolerances.is_empty() {
            model.diagnostics.push(PmiDiagnostic {
                kind: PmiDiagnosticKind::PresentationWithoutSemanticLink,
                entity: Some(line.source_entity),
                message: "presentation polyline has no explicit semantic PMI link".into(),
            });
        }
    }
    let linked = model
        .presentation_polylines
        .iter()
        .filter_map(|line| line.semantic_entity)
        .collect::<BTreeSet<_>>();
    for semantic in model
        .tolerances
        .iter()
        .map(|t| t.entity)
        .chain(model.datum_features.iter().map(|d| d.entity))
    {
        if !linked.contains(&semantic) {
            model.diagnostics.push(PmiDiagnostic {
                kind: PmiDiagnosticKind::SemanticWithoutPresentation,
                entity: Some(semantic),
                message: "semantic PMI has no explicitly linked presentation polyline".into(),
            });
        }
    }
    for root in presentation_roots {
        let is_tessellated = components(entities, root)
            .ok()
            .is_some_and(|parts| parts.iter().any(|(ty, _)| ty.contains("TESSELLATED")));
        if is_tessellated {
            model.diagnostics.push(PmiDiagnostic { kind: PmiDiagnosticKind::UnsupportedPresentation, entity: Some(root), message: "tessellated PMI presentation is retained only as a diagnostic; no semantic value is inferred".into() });
        }
    }
    model
        .diagnostics
        .sort_by(|a, b| (&a.kind, a.entity, &a.message).cmp(&(&b.kind, b.entity, &b.message)));
    Ok(())
}
