//! A body with a recipe has one authority. Keep the display, selected
//! revision and future undo/redo geometry in the same world frame.
use super::*;
use value_codec::json;

type Matrix = [[f64; 4]; 4];

// These commands copy their input record and overwrite its mesh or B-rep.
// They cannot publish the old parametric recipe with the new geometry.
pub(crate) fn check_edit_history(request: &Value) -> Result<()> {
    let retained = |b: &Value| {
        ["directJournal", "featureHistory", "exactFullRound"]
            .iter()
            .any(|key| b.get(*key).is_some())
    };
    let conflict = match request["op"].as_str().unwrap_or("") {
        "cad_thread_body" | "cad_texture_body" | "cad_edge_edit" | "cad_planar_edit"
        | "cad_split_body" | "cad_hole_body" => retained(&request["body"]),
        "cad_boolean_bodies" | "cad_draft_bodies" => request["bodies"]
            .as_array()
            .is_some_and(|bodies| bodies.iter().any(retained)),
        _ => false,
    };
    if conflict {
        return Err(input(
            "Edit the retained feature or use an independent copy before changing this body",
        ));
    }
    Ok(())
}

fn round(body: &mut Value, matrix: Matrix) -> Result<Mesh> {
    let state = &mut body["exactFullRound"];
    let segments: usize = field(state, "segments")?;
    if !(1..=32).contains(&segments) || state.as_object().is_none_or(|m| m.len() != 2) {
        return Err(input("Invalid Full Round display settings"));
    }
    let mut placed = bridge_cad::request(json!({"op":"brep_full_round","action":"place",
        "matrix":matrix, "history":state["history"]}))?;
    let index: usize = field(&placed, "cursor")?;
    let doc = placed["document"].take();
    let revision = doc["revisions"]
        .as_array()
        .and_then(|r| r.get(index))
        .ok_or_else(|| input("Missing placed Full Round revision"))?;
    let display = crate::cad_full_round_exact::sample(json!({"op":"cad_full_round_exact_display",
        "segments":segments,"artifact":revision["artifact"]}))?;
    crate::brep_display::prepare(&display.mesh)?;
    state["history"] = doc;
    Ok(display.mesh)
}

pub(super) fn place(mut body: Value, mesh: Mesh, matrix: Matrix) -> Result<Value> {
    if body.as_object().is_none() {
        return Err(input("Expected body record"));
    }
    let direct = body.get("directJournal").is_some();
    let feature = body.get("featureHistory").is_some();
    let exact = body.get("exactFullRound").is_some();
    let brep = body.get("brep").is_some();
    if (direct && feature)
        || (exact && brep)
        || ((direct || feature) && !brep)
        || ((direct || feature || exact) && body.get("instance").is_some())
    {
        return Err(input("Conflicting body geometry and edit history"));
    }
    let display = if exact {
        round(&mut body, matrix)?
    } else {
        if direct || feature {
            let (key, op) = if direct {
                ("directJournal", "brep_direct_history")
            } else {
                ("featureHistory", "brep_feature_history")
            };
            let mut request = json!({"op":op,"action":"place","matrix":matrix});
            request["document"] = body[key].take();
            request["current"] = body["brep"].take();
            let mut state = bridge_cad::request(request)?;
            body["brep"] = state["model"].take();
            body[key] = state["document"].take();
        } else if brep {
            let model = brep_core::transform::affine(&field(&body, "brep")?, matrix)?;
            body["brep"] = encode(model)?;
        }
        mesh.transform(matrix)?
    };
    body["mesh"] = encode(display)?;
    Ok(body)
}

#[cfg(test)]
mod tests;
