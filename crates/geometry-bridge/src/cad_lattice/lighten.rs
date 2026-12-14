//! Atomic single and multi-body workbench cuts. An exact body must either
//! return a new retained solid, display and matching journal or fail.
use super::*;
use crate::take_field;
use std::collections::BTreeSet;
use value_codec::json;

fn exact(v: &Value, mut body: Value) -> Result<Value> {
    let model = body["brep"].take();
    let document = if body.get("directJournal").is_some() {
        body["directJournal"].take()
    } else {
        bridge_cad::request(json!({"op":"brep_direct_history","action":"create","model":model}))?["document"].take()
    };
    let rows = document["events"]
        .as_array()
        .ok_or_else(|| input("Expected a direct B-rep journal"))?;
    let id = (1..=65)
        .map(|n| format!("lighten_{n}"))
        .find(|candidate| {
            !rows
                .iter()
                .any(|r| r["change"]["id"].as_str() == Some(candidate.as_str()))
        })
        .ok_or_else(|| input("Direct journal is full"))?;
    let edit = json!({"kind":"lighten","pattern":v["pattern"],"axis":v["axis"],
        "cellMm":v["cell"],"ribMm":v["rib"],"rimMm":v["rim"],"topMm":v["top"],"bottomMm":v["bottom"],
        "seed":v["seed"],"jitter":v["jitter"],"lineWidthMm":v["lineWidth"],"perimeters":v["perimeters"]});
    let mut result = bridge_cad::request(
        json!({"op":"brep_direct_history","action":"commit","document":document,
        "current":model,"change":{"type":"append","id":id,"edit":edit}}),
    )?;
    let m: brep_core::Model = field(&result, "model")?;
    let display = crate::brep::nurbs_structural(&m, 8)?.built.mesh;
    let check = display.inspect()?;
    if !check.closed || check.signed_volume_mm3 <= 0. || check.degenerate_triangles != 0 {
        return Err(input(
            "Cannot display the exact lightened solid as a closed mesh",
        ));
    }
    body["mesh"] = encode(display)?;
    body["brep"] = result["model"].take();
    body["directJournal"] = result["document"].take();
    Ok(body)
}
fn one(v: &Value, body: Value) -> Result<Value> {
    if [
        "instance",
        "livePattern",
        "exactFullRound",
        "featureHistory",
    ]
    .iter()
    .any(|k| body.get(*k).is_some())
    {
        return Err(input(
            "Detach instances or edit the retained feature before lightening",
        ));
    }
    if body.get("brep").is_some() {
        return exact(v, body);
    }
    if body.get("directJournal").is_some() {
        return Err(input("Direct history requires its exact B-rep"));
    }
    polygon(v, body)
}
pub fn lightening(mut v: Value) -> Result<Value> {
    if v.get("bodies").is_none() {
        let body = take_field(&mut v, "body")?;
        return one(&v, body);
    }
    if v.get("body").is_some() {
        return Err(input("Provide either one body or a selection"));
    }
    let bodies: Vec<Value> = take_field(&mut v, "bodies")?;
    if !(1..=128).contains(&bodies.len()) {
        return Err(input("Select 1..128 bodies for lightening"));
    }
    let mut seen = BTreeSet::new();
    for b in &bodies {
        let id = b["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or_else(|| input("Missing body ID"))?;
        if !seen.insert(id) {
            return Err(input("Body IDs must be unique"));
        }
    }
    let mut out = Vec::with_capacity(bodies.len());
    for b in bodies {
        out.push(one(&v, b)?);
    }
    Ok(Value::Array(out))
}

fn polygon(v: &Value, body: Value) -> Result<Value> {
    let mesh: Mesh = field(&body, "mesh")?;
    let spatial = matches!(
        v["pattern"].as_str(),
        Some("bone" | "spatial" | "bcc" | "octet")
    );
    let options = polygon_core::lattice_tools::LighteningOptions {
        pattern: field(v, "pattern")?,
        axis: field(v, "axis")?,
        cell: field(v, "cell")?,
        rib: field(v, "rib")?,
        rim: field(v, "rim")?,
        bottom: field(v, "bottom")?,
        top: field(v, "top")?,
        seed: field(v, "seed")?,
        jitter: field(v, "jitter")?,
        line_width: field(v, "lineWidth")?,
        perimeters: field(v, "perimeters")?,
        skin: if spatial && v.get("skin").is_some_and(|v| !v.is_null()) {
            field(v, "skin")?
        } else {
            0.
        },
        step: if spatial && v.get("step").is_some_and(|v| !v.is_null()) {
            field(v, "step")?
        } else {
            0.
        },
        wall_depth: if spatial && v.get("wallDepth").is_some_and(|v| !v.is_null()) {
            field(v, "wallDepth")?
        } else {
            0.
        },
        open_top: if spatial && v.get("openTop").is_some_and(|v| !v.is_null()) {
            field(v, "openTop")?
        } else {
            false
        },
        keep_core: if spatial && v.get("keepCore").is_some_and(|v| !v.is_null()) {
            field(v, "keepCore")?
        } else {
            false
        },
        diagonals: if spatial && v.get("diagonals").is_some_and(|v| !v.is_null()) {
            field(v, "diagonals")?
        } else {
            false
        },
    };
    let mesh = polygon_core::lattice_tools::lighten(mesh, options)?;
    let mut output = body
        .as_object()
        .ok_or_else(|| input("Expected body record"))?
        .clone();
    output.insert("mesh".into(), encode(mesh)?);
    Ok(Value::Object(output))
}

#[cfg(test)]
mod tests;
