//! In-memory interchange. Preserve the source identity / coverage reports,
//! and make a validated assembly reusable without flattening repeated parts.
use brep_core::Model;
use bridge_codec::{Result, Value, array_field, field, input, json, take_field};
use cad_step::{
    StepAssemblyOccurrence, StepIdentityReport, StepLengthUnit as StepUnit, StepSharedAssembly,
    step_interchange_v3::StepSemanticMetadata, iges_interchange_v2::IgesLengthUnit as IgesUnit,
};
use nurbs_core::numerics::progress::Stage;

/// What whoever watches a file being read is told. The last part checks what the others built.
const STAGE: &str = "STEP import";
const IMPORT_PARTS: usize = 4;

pub(super) fn step_unit(v: &Value) -> Result<StepUnit> {
    match v["units"].as_str() {
        Some("mm") => Ok(StepUnit::Millimetre),
        Some("cm") => Ok(StepUnit::Centimetre),
        Some("m") => Ok(StepUnit::Metre),
        Some("in") => Ok(StepUnit::Inch),
        _ => Err(input("Unsupported STEP length unit")),
    }
}

/// The original geometry ABI omitted units and always wrote millimetres.
pub fn document_unit(v: &Value) -> Result<StepUnit> {
    if v.get("units").is_some() {
        step_unit(v)
    } else {
        Ok(StepUnit::Millimetre)
    }
}

/// Rows of `{name, faces, texts: [{name, value}], lengthsMm: [{name, value}]}`; absent means none.
pub fn face_attributes(v: &Value) -> Result<Vec<cad_step::StepFaceAttributes>> {
    let Some(rows) = v.as_array() else {
        return if v.is_null() { Ok(vec![]) } else { Err(input("Expected an array of face attributes")) };
    };
    if rows.len() > 256 {
        return Err(input("At most 256 groups of faces may have attributes"));
    }
    fn named<T: for<'a> value_codec::Deserialize<'a>>(row: &Value, key: &str) -> Result<Vec<(String, T)>> {
        let rows: Vec<Value> = field(row, key)?;
        rows.iter().map(|v| Ok((field(v, "name")?, field(v, "value")?))).collect()
    }
    let read = |row: &Value| {
        Ok(cad_step::StepFaceAttributes {
            faces: field(row, "faces")?,
            name: field(row, "name")?,
            texts: named(row, "texts")?,
            lengths_mm: named(row, "lengthsMm")?,
        })
    };
    rows.iter().map(read).collect()
}

pub fn write_assembly(a: &StepSharedAssembly, v: &Value, unit: StepUnit) -> Result<String> {
    let grouped = ["groups", "parents", "colours"]
        .iter()
        .any(|k| v.get(k).is_some());
    if !grouped {
        return cad_step::export_step_shared_assembly_in_units(a, unit);
    }
    let groups: Vec<String> = field(v, "groups")?;
    let parents: Vec<Option<usize>> = field(v, "parents")?;
    let names: Vec<_> = groups.iter().map(String::as_str).collect();
    let colours = if let Some(styles) = v.get("colours") {
        let rows = styles
            .as_array()
            .ok_or_else(|| input("Expected an occurrence colour array"))?;
        Some(
            rows.iter()
                .map(|row| {
                    if row.is_null() {
                        return Ok(None);
                    }
                    let name = row["name"]
                        .as_str()
                        .ok_or_else(|| input("Expected a colour name"))?;
                    Ok(Some(cad_step::StepOccurrenceColour {
                        name,
                        rgb: field(row, "rgb")?,
                    }))
                })
                .collect::<Result<Vec<_>>>()?,
        )
    } else {
        None
    };
    if v.get("groupParents").is_none() && v.get("groupPlacements").is_none() {
        return cad_step::export_grouped_step_assembly_in_units(
            a,
            &names,
            &parents,
            colours.as_deref(),
            unit,
        );
    }
    let group_parents: Vec<Option<usize>> = field(v, "groupParents")?;
    let placements: Vec<[[f64; 4]; 4]> = field(v, "groupPlacements")?;
    if group_parents.len() != names.len() || placements.len() != names.len() {
        return Err(input("Expected one parent and one placement per group"));
    }
    let nested: Vec<_> = names
        .iter()
        .zip(group_parents)
        .zip(placements)
        .map(|((name, parent), placement)| cad_step::StepAssemblyGroup {
            name,
            parent,
            placement,
        })
        .collect();
    cad_step::export_nested_step_assembly_in_units(a, &nested, &parents, colours.as_deref(), unit)
}

fn iges_unit(v: &Value) -> Result<IgesUnit> {
    match v["units"].as_str() {
        Some("mm") => Ok(IgesUnit::Millimeter),
        Some("cm") => Ok(IgesUnit::Centimeter),
        Some("m") => Ok(IgesUnit::Meter),
        Some("in") => Ok(IgesUnit::Inch),
        Some("ft") => Ok(IgesUnit::Foot),
        Some("mi") => Ok(IgesUnit::Mile),
        Some("km") => Ok(IgesUnit::Kilometer),
        Some("mil") => Ok(IgesUnit::Mil),
        Some("um") => Ok(IgesUnit::Micrometer),
        Some("uin") => Ok(IgesUnit::Microinch),
        _ => Err(input("Unsupported IGES length unit")),
    }
}

fn identity(r: &StepIdentityReport) -> Value {
    json!({"preserved":r.preserved,"source":r.source,"preservedCount":r.preserved_count,
        "createdCount":r.created_count,"lostCount":r.lost_count})
}

fn step_report(r: &cad_step::step_interchange_v3::StepV3Report) -> Value {
    json!({"identity":identity(&r.identity),"ignoredEntities":r.ignored_entities,
        "metadataLoss":r.metadata_loss,"instanceCount":r.instance_count,
        "reachableCount":r.reachable_count, "definitionIdentities":r.definition_identities,
        "occurrenceIdentities":r.occurrence_identities,"productHierarchy":r.product_hierarchy,
        "externalReferences":r.external_references,"trimRepairs":trim_repairs(&r.trim_repairs)})
}

pub fn trim_repairs(repairs: &[cad_step::TrimRepair]) -> Vec<Value> {
    repairs
        .iter()
        .map(|a| {
            json!({
                "entity":a.entity,"curve":a.curve,"action":a.action,
                "chartOrigin":a.chart_origin,"agreementCells":a.agreement_cells
            })
        })
        .collect()
}

fn iges_report(r: &cad_step::IgesV2Report) -> Value {
    json!({"identity":identity(&r.identity),"ignoredMetadata":r.ignored_metadata,"trimRepairs":trim_repairs(&r.trim_repairs),
        "entityCount":r.entity_count,"topologyCount":r.topology_count,
        "unitFlag":r.units.declared_flag,"scaleToMm":r.units.applied_scale_to_mm,
        "blanked":r.discarded.blanked,"dependentWithoutOwner":r.discarded.dependent_without_owner})
}

pub(super) fn export(mut v: Value) -> Result<Value> {
    let model: Model = super::solids::operand(&mut v, "model")?;
    let check = model.validate_continuous(field(&v, "maxCells")?)?;
    let (text, report) = match v["format"].as_str() {
        Some("step") => {
            let (text, _, r) = cad_step::export_step_v9_in_units(
                &model,
                step_unit(&v)?,
                field(&v, "sharePoints")?,
            )?;
            (text, step_report(&r))
        }
        Some("iges") => {
            if field::<bool>(&v, "sharePoints")? {
                return Err(input("sharePoints is available only for STEP"));
            }
            let (text, _, r) = cad_step::export_iges_v2_in_units(&model, iges_unit(&v)?)?;
            (text, iges_report(&r))
        }
        _ => return Err(input("Expected STEP or IGES")),
    };
    Ok(json!({"text":text,"report":report,"validation":check}))
}

/// The file size that the import dialog admits.
const MAX_TEXT_MIB: usize = 16;

pub(super) fn text(v: &Value) -> Result<&str> {
    v["text"]
        .as_str()
        .filter(|t| !t.trim().is_empty() && t.len() <= MAX_TEXT_MIB * 1024 * 1024)
        .ok_or_else(|| input(format!("Expected a nonempty document of at most {MAX_TEXT_MIB} MiB")))
}

pub(super) fn import(v: &Value) -> Result<Value> {
    let source = text(v)?;
    let (model, report) = match v["format"].as_str() {
        Some("step") => {
            let cells = field(v, "maxCells")?;
            let mut parts = Stage::new(STAGE, IMPORT_PARTS);
            parts.steps(IMPORT_PARTS - 1)?;
            let result = cad_step::import_step_geometry(source)?;
            parts.step()?;
            return step_geometry(&result, cells);
        }
        Some("iges") => {
            let (model, _, r) = cad_step::import_iges_v2(source)?;
            (model, iges_report(&r))
        }
        _ => return Err(input("Expected STEP or IGES")),
    };
    let check = model.validate_continuous(field(v, "maxCells")?)?;
    Ok(json!({"model":model,"report":report,"validation":check}))
}

fn step_geometry(result: &cad_step::StepGeometryImport, max_cells: usize) -> Result<Value> {
    let mut report = step_report(&result.report);
    report["protocol"] = json!(result.protocol);
    let check = result.model.validate_continuous(max_cells)?;
    Ok(json!({"model":result.model,"report":report,"validation":check}))
}

/// `brep_exchange_import` of a STEP text with its product tree, from one build of the model.
/// With `shared` the model holds each repeated part of an assembly once.
pub fn import_step_with_scene(
    v: &Value,
) -> Result<(Value, brep_core::Model, Result<StepSemanticMetadata>)> {
    let cells = field(v, "maxCells")?;
    let mut parts = Stage::new(STAGE, IMPORT_PARTS);
    parts.steps(IMPORT_PARTS - 1)?;
    if v["shared"].as_bool() != Some(true) {
        let (result, scene) = cad_step::import_step_geometry_with_scene(text(v)?)?;
        parts.step()?;
        return Ok((step_geometry(&result, cells)?, result.model, scene));
    }
    let (result, scene, pmi) = cad_step::import_step_shared_scene(text(v)?)?;
    parts.step()?;
    let mut imported = step_geometry(&result, cells)?;
    imported["pmi"] = crate::step_pmi::shared(&pmi)?;
    Ok((imported, result.model, scene))
}

fn validate_all(models: &[brep_core::Model], max_cells: usize) -> Result<Vec<brep_core::Report>> {
    let mut stage = Stage::new("boundary check", models.len());
    let check = |model: &brep_core::Model| {
        stage.step()?;
        model.validate_continuous(max_cells)
    };
    models.iter().map(check).collect()
}

pub(super) fn export_assembly(mut v: Value) -> Result<Value> {
    let definitions = take_field(&mut v, "definitions")?;
    let occurrences = array_field(&v, "occurrences")?
        .iter()
        .map(|item| {
            Ok(StepAssemblyOccurrence {
                definition: field(item, "definition")?,
                transform: field(item, "transform")?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let a = StepSharedAssembly::from_placed_solids(definitions, occurrences)?;
    let max_cells = field(&v, "maxCells")?;
    validate_all(a.definitions(), max_cells)?;
    let text = write_assembly(&a, &v, step_unit(&v)?)?;
    Ok(
        json!({"text":text,"definitionCount":a.definitions().len(),"occurrenceCount":a.occurrences().len()}),
    )
}

pub(super) fn import_assembly(v: &Value) -> Result<Value> {
    let max_cells = field(v, "maxCells")?;
    let mut parts = Stage::new(STAGE, IMPORT_PARTS);
    parts.steps(IMPORT_PARTS - 1)?;
    let a = cad_step::import_step_shared_assembly(text(v)?)?;
    parts.step()?;
    let checks = validate_all(a.definitions(), max_cells)?;
    let occurrences: Vec<_> = a
        .occurrences()
        .iter()
        .map(|o| json!({"definition":o.definition,"transform":o.transform}))
        .collect();
    Ok(
        json!({"definitions":a.definitions(),"occurrences":occurrences,"validation":checks,"trimRepairs":trim_repairs(&a.trim_repairs)}),
    )
}
