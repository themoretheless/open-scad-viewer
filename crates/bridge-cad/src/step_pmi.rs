//! AP242 metadata for a retained source document. Face bindings are resolved
//! from the imported topology. Clients cannot provide their own entity map.
use brep_core::TopoId;
use bridge_codec::{
    Result, Value, array_field, field, input, json, require_exact_fields, take_field,
};
use cad_step::{
    AnnotatedStep, BoundPmi, StepDatumInput, StepDimensionInput, StepDimensionKind,
    StepImportWithPmi, StepToleranceInput, append_step_presentation, append_step_requirements,
    import_step_v10_with_pmi,
    step_pmi::{GeometricToleranceKind, PmiPresentationLayout},
};
use std::collections::BTreeMap;

fn target(v: &Value) -> Result<TopoId> {
    TopoId::parse(&field::<String>(v, "faceId")?).map_err(input)
}

fn tolerance(v: &Value) -> Result<StepToleranceInput> {
    require_exact_fields(
        v,
        &["name", "kind", "magnitudeMm", "faceId", "datums"],
        "STEP tolerance",
    )?;
    let kind = GeometricToleranceKind::from_step(&field::<String>(v, "kind")?)
        .ok_or_else(|| input("Unknown geometric tolerance kind"))?;
    let refs = array_field(v, "datums")?;
    if refs.len() > 3 {
        return Err(input("Too many STEP datum references"));
    }
    let mut datums = Vec::new();
    for r in refs {
        require_exact_fields(r, &["label", "faceId"], "STEP datum")?;
        datums.push(StepDatumInput {
            label: field(r, "label")?,
            face_id: target(r)?,
        });
    }
    Ok(StepToleranceInput {
        name: field(v, "name")?,
        kind,
        magnitude_mm: field(v, "magnitudeMm")?,
        face_id: target(v)?,
        datums,
    })
}

fn dimension(v: &Value) -> Result<StepDimensionInput> {
    let keys = ["kind", "faceId", "toFaceId", "deviations"];
    require_exact_fields(v, &keys, "STEP dimension")?;
    let kind = match field::<String>(v, "kind")?.as_str() {
        "diameter" => StepDimensionKind::Diameter,
        "radius" => StepDimensionKind::Radius,
        "distance" => StepDimensionKind::Distance,
        "angle" => StepDimensionKind::Angle,
        _ => return Err(input("Unknown STEP dimension kind")),
    };
    let to: Option<String> = field(v, "toFaceId")?;
    Ok(StepDimensionInput {
        kind,
        face_id: target(v)?,
        to_face_id: to.map(|id| TopoId::parse(&id).map_err(input)).transpose()?,
        deviations: field(v, "deviations")?,
    })
}

fn layouts(v: &Value) -> Result<BTreeMap<usize, PmiPresentationLayout>> {
    let rows = array_field(v, "layouts")?;
    if !(1..=2048).contains(&rows.len()) {
        return Err(input("Expected 1 to 2048 STEP frame layouts"));
    }
    let mut out = BTreeMap::new();
    for row in rows {
        require_exact_fields(row, &["entity", "anchorMm", "frameOriginMm"], "STEP layout")?;
        let item = PmiPresentationLayout {
            anchor: field(row, "anchorMm")?,
            frame_origin: field(row, "frameOriginMm")?,
        };
        if out.insert(field(row, "entity")?, item).is_some() {
            return Err(input("Duplicate STEP frame layout"));
        }
    }
    Ok(out)
}

/// Status, annotations and the refusal that stands in their place.
fn content(pmi: &BoundPmi) -> Result<(&'static str, Value, Value)> {
    Ok(match pmi {
        Ok(model) => {
            let status = if model.is_presentation_only() {
                "presentation-only"
            } else if !model.tolerances.is_empty()
                || !model.datum_features.is_empty()
                || !model.dimensions.is_empty()
            {
                "semantic"
            } else if !model.diagnostics.is_empty() {
                "unresolved"
            } else {
                "empty"
            };
            let text = model.to_json().map_err(|e| input(e.to_string()))?;
            let data: Value = value_codec::from_str_strict(&text)
                .map_err(|_| input("Invalid STEP annotation report"))?;
            (status, data, Value::Null)
        }
        Err(e) => (
            "unresolved",
            Value::Null,
            json!({"kind":format!("{:?}",e.kind),"entity":e.entity,"message":e.message}),
        ),
    })
}

/// The annotations of an assembly that is too large for one document.
pub(super) fn shared(pmi: &BoundPmi) -> Result<Value> {
    let (_, data, err) = content(pmi)?;
    Ok(json!({"pmi":data,"error":err}))
}

pub fn report(doc: &StepImportWithPmi) -> Result<Value> {
    bound(&doc.model, &doc.document.graph_identity, &doc.pmi)
}

fn bound(model: &brep_core::Model, identity: &str, pmi: &BoundPmi) -> Result<Value> {
    let ids: Vec<_> = model.1.faces.iter().map(ToString::to_string).collect();
    let (status, data, err) = content(pmi)?;
    Ok(json!({"schema":"step-bound-pmi/1","graphIdentity":identity,
        "status":status,"units":"mm","faceIds":ids,"pmi":data,"error":err,"permitsTopologyChange":false}))
}

pub(super) fn run(mut v: Value) -> Result<Value> {
    let action = field::<String>(&v, "action")?;
    let mut keys = match action.as_str() {
        "read" => vec!["op", "action", "text"],
        "annotate" => vec!["op", "action", "text", "tolerances"],
        "dimension" => vec!["op", "action", "text", "dimensions"],
        "presentation" => vec!["op", "action", "text", "heightMm", "layouts"],
        _ => return Err(input("Unknown AP242 annotation action")),
    };
    // An assembly beyond one model keeps every repeated part once.
    let shared = action != "read" && v.get("shared").is_some();
    if shared {
        keys.push("shared");
    }
    require_exact_fields(&v, &keys, "STEP PMI request")?;
    let shared = shared && field::<bool>(&v, "shared")?;
    let text = take_field::<String>(&mut v, "text")?;
    let doc: AnnotatedStep = match action.as_str() {
        "read" => {
            let doc = import_step_v10_with_pmi(&text)?;
            return Ok(json!({"report":report(&doc)?,"text":null}));
        }
        "annotate" => {
            let rows = array_field(&v, "tolerances")?;
            if !(1..=128).contains(&rows.len()) {
                return Err(input("Expected 1 to 128 STEP tolerances"));
            }
            let changes = rows.iter().map(tolerance).collect::<Result<Vec<_>>>()?;
            append_step_requirements(&text, &changes, &[], shared)?
        }
        "dimension" => {
            let rows = array_field(&v, "dimensions")?;
            if !(1..=128).contains(&rows.len()) {
                return Err(input("Expected 1 to 128 STEP dimensions"));
            }
            let changes = rows.iter().map(dimension).collect::<Result<Vec<_>>>()?;
            append_step_requirements(&text, &[], &changes, shared)?
        }
        _ => append_step_presentation(&text, &layouts(&v)?, field(&v, "heightMm")?, shared)?,
    };
    let result = bound(&doc.model, &doc.graph_identity, &Ok(doc.pmi))?;
    Ok(json!({"report":result,"text":doc.source}))
}
