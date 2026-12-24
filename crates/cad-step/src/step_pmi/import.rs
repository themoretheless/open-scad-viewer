//! AP242 semantic GD&T and its deliberately separate graphic presentation.

use super::*;
use crate::step_part21::{Entity, Value, call, components, list, number, one_ref, parse, refs};
use brep_core::TopoId;
use std::collections::{BTreeMap, BTreeSet};

const MAX_PMI_DEPTH: usize = 64;

fn semantic_error(kind: PmiErrorKind, entity: usize, message: impl Into<String>) -> PmiError {
    PmiError::new(kind, Some(entity), message)
}

fn parse_error(error: nurbs_core::Error) -> PmiError {
    PmiError::new(PmiErrorKind::MalformedPart21, None, error.message)
}

fn text(value: &Value, entity: usize, what: &str) -> PmiResult<String> {
    match value {
        Value::String(s) => {
            crate::step_interchange_v3::step_xde::decode_step_string(s).map_err(parse_error)
        }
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
    )
}

pub(crate) mod binding;
mod attributes;
mod magnitude;

mod datums;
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
    import_parsed_pmi(&entities, &faces)
}

pub(crate) fn import_parsed_pmi(
    entities: &BTreeMap<usize, Entity>,
    face_entities: &binding::Faces,
) -> PmiResult<StepPmiModel> {
    let mut model = StepPmiModel::default();
    let mut aspect_ids = BTreeSet::new();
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
        if let Some((_, args)) = parts
            .iter()
            .find(|(ty, _)| *ty == "SHAPE_ASPECT_RELATIONSHIP")
        {
            if args.len() != 4 {
                return Err(semantic_error(
                    PmiErrorKind::MalformedSemantic,
                    id,
                    "SHAPE_ASPECT_RELATIONSHIP requires four arguments",
                ));
            }
            let relating = one_ref(&args[2], "relating shape_aspect")
                .map_err(|e| semantic_error(PmiErrorKind::MalformedSemantic, id, e.message))?;
            let related = one_ref(&args[3], "related shape_aspect")
                .map_err(|e| semantic_error(PmiErrorKind::MalformedSemantic, id, e.message))?;
            if !aspect_ids.contains(&relating) || !aspect_ids.contains(&related) {
                return Err(semantic_error(
                    PmiErrorKind::MalformedSemantic,
                    id,
                    "shape_aspect relationship endpoint is not a shape_aspect",
                ));
            }
            model
                .shape_aspect_relationships
                .push(ShapeAspectRelationship {
                    entity: id,
                    name: text(&args[0], id, "relationship name")?,
                    description: text(&args[1], id, "relationship description")?,
                    relating,
                    related,
                });
        }
    }

    let mut index = binding::Index::build(
        entities,
        &aspect_ids,
        &model.shape_aspect_relationships,
        face_entities,
    )?;
    let attributes::Collected { mut attributes, unread } = attributes::collect(entities, &aspect_ids)?;
    model.diagnostics.extend(unread.into_iter().map(|(entity, name)| PmiDiagnostic {
        kind: PmiDiagnosticKind::UnreadAttribute,
        entity: Some(entity),
        message: format!("The value of the attribute \"{name}\" is not text, a number or a length"),
    }));
    for &aspect in &aspect_ids {
        let parts = components(entities, aspect)
            .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, aspect, e.message))?;
        let (_, args) = parts
            .iter()
            .find(|(ty, _)| is_shape_aspect_type(ty))
            .expect("aspect_ids only holds entities with a shape-aspect component");
        let binding::Targets { related: related_aspects, faces: candidate_face_ids, unique: face_id, incomplete } =
            index.resolve(aspect)?;
        let attributes = attributes.remove(&aspect).unwrap_or_default();
        if let Some(face) = face_id {
            model.shape_aspect_to_face.insert(aspect, face);
        // Attributes describe a group of faces by design.
        } else if !candidate_face_ids.is_empty() && (incomplete || attributes.is_empty()) {
            model.diagnostics.push(PmiDiagnostic {
                kind: PmiDiagnosticKind::AmbiguousFaceBinding,
                entity: Some(aspect),
                message: "shape_aspect includes multiple or unresolved targets".into(),
            });
        }
        model.shape_aspects.push(ShapeAspect {
            entity: aspect,
            name: args
                .first()
                .map_or(Ok(String::new()), |v| text(v, aspect, "shape_aspect name"))?,
            description: args.get(1).map_or(Ok(String::new()), |v| {
                text(v, aspect, "shape_aspect description")
            })?,
            face_id,
            candidate_face_ids,
            related_aspects,
            attributes,
        });
    }

    let datum_features = features(entities, &aspect_ids, &mut model)?;

    for &id in entities.keys() {
        let parts = components(entities, id)
            .map_err(|e| semantic_error(PmiErrorKind::MalformedPart21, id, e.message))?;
        let tolerance_part = parts
            .iter()
            .find(|(ty, _)| GeometricToleranceKind::from_step(ty).is_some());
        if parts
            .iter()
            .filter(|(ty, _)| GeometricToleranceKind::from_step(ty).is_some())
            .count()
            > 1
            || parts.iter().any(|(ty, _)| {
                ty.starts_with("GEOMETRIC_TOLERANCE_WITH_")
                    && !matches!(
                        *ty,
                        "GEOMETRIC_TOLERANCE_WITH_MODIFIERS"
                            | "GEOMETRIC_TOLERANCE_WITH_DATUM_REFERENCE"
                    )
            })
        {
            return Err(semantic_error(
                PmiErrorKind::UnsupportedEntity,
                id,
                "Compound or specialized geometric tolerance requires additional semantics",
            ));
        }
        let Some((kind_name, _)) = tolerance_part else {
            if parts.iter().any(|(ty, _)| *ty == "GEOMETRIC_TOLERANCE") {
                return Err(semantic_error(
                    PmiErrorKind::UnsupportedEntity,
                    id,
                    "generic or unsupported geometric_tolerance subtype",
                ));
            }
            continue;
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
        let face_id = model.shape_aspect_to_face.get(&shape_aspect).copied().ok_or_else(|| semantic_error(PmiErrorKind::DanglingFace, id, format!("toleranced shape_aspect #{shape_aspect} has no unique persistent face binding")))?;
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
            tolerance_datums(
                entities,
                v,
                &model.shape_aspect_to_face,
                &datum_features,
                id,
            )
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
        model.tolerances.push(GeometricTolerance {
            entity: id,
            name: text(&args[0], id, "tolerance name")?,
            description: text(&args[1], id, "tolerance description")?,
            kind,
            magnitude,
            shape_aspect,
            face_id,
            modifiers,
            datum_references,
        });
    }

    attach_presentation(entities, &mut model)?;
    model.validate()?;
    Ok(model)
}

fn attach_presentation(
    entities: &BTreeMap<usize, Entity>,
    model: &mut StepPmiModel,
) -> PmiResult<()> {
    let (polylines, presentation_roots) = imported_presentation(entities)?;
    model.presentation_polylines = polylines;
    if model.tolerances.is_empty()
        && model.datum_features.is_empty()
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
