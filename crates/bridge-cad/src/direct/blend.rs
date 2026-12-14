//! All references, including the first support of an asymmetric law, are
//! bound against the same pre-edit B-rep. No partial transition is committed.
use super::*;
use brep_core::analytic_features::{PrismFinish, finish_prism_edges};
use std::collections::BTreeSet;

fn law(v: &Value, key: &str) -> Result<Vec<f64>> {
    let values = field::<Vec<f64>>(v, key)?;
    if !(1..=8).contains(&values.len()) || values.iter().any(|d| !d.is_finite() || *d <= 0.) {
        return Err(input(
            "Use 1..8 positive Bernstein size coefficients per law",
        ));
    }
    Ok(values)
}
fn selections(v: &Value) -> Result<&[Value]> {
    let edges = v["edges"]
        .as_array()
        .filter(|items| (1..=128).contains(&items.len()))
        .ok_or_else(|| input("Select 1..128 longitudinal edges"))?;
    for item in edges {
        let keys: &[&str] = match item["kind"].as_str() {
            Some("round") => &["kind", "edge", "radiiMm"],
            Some("g2" | "g3" | "chamfer") => &["kind", "edge", "face", "firstMm", "otherMm"],
            _ => return Err(input("Choose round, chamfer, g2 or g3 for each edge")),
        };
        require_exact_fields(item, keys, "Edge finish")?;
        for key in keys.iter().filter(|k| k.ends_with("Mm")) {
            law(item, key)?;
        }
    }
    Ok(edges)
}
pub(super) fn canonical(m: &Model, v: &Value) -> Result<Value> {
    let mut edges = selections(v)?.to_vec();
    for item in &mut edges {
        let i = bind(&m.1.edges, &item["edge"])?;
        item["edge"] = json!(m.1.edges[i].to_string());
        if item.get("face").is_some() {
            let f = bind(&m.1.faces, &item["face"])?;
            item["face"] = json!(m.1.faces[f].to_string());
        }
    }
    Ok(json!({"kind":"blend","edges":edges}))
}
pub(super) fn inputs(v: &Value) -> Result<Vec<String>> {
    let mut ids = Vec::new();
    let mut seen = BTreeSet::new();
    for item in selections(v)? {
        let edge = field::<String>(item, "edge")?;
        if !edge.starts_with("e:") || !seen.insert(edge.clone()) {
            return Err(input("Each blend needs a distinct authored edge ID"));
        }
        ids.push(edge);
        if item.get("face").is_some() {
            let face = field::<String>(item, "face")?;
            if !face.starts_with("f:") {
                return Err(input("Use the ID of the first supporting face"));
            }
            ids.push(face);
        }
    }
    Ok(ids)
}

pub(super) fn execute(m: &Model, v: &Value) -> Result<(Model, Value)> {
    let mut edits = vec![];
    for item in selections(v)? {
        let edge = bind(&m.1.edges, &item["edge"])?;
        let kind = item["kind"].as_str();
        edits.push(if kind == Some("round") {
            PrismFinish::Round {
                edge,
                radii_mm: law(item, "radiiMm")?,
            }
        } else {
            PrismFinish::Setbacks {
                edge,
                face: bind(&m.1.faces, &item["face"])?,
                first_mm: law(item, "firstMm")?,
                other_mm: law(item, "otherMm")?,
                order: match kind {
                    Some("g2") => 2,
                    Some("g3") => 3,
                    _ => 0,
                },
            }
        });
    }
    let out = finish_prism_edges(m, &edits)?;
    let rails=out.rails.into_iter().map(|r|json!({
        "edgeId":r.source.to_string(),"contacts":r.contacts.map(|s|s.to_string()),
        "faceId":r.transition.to_string(),"continuity":r.continuity,"removedMm3":r.removed_mm3
    })).collect::<Vec<_>>();
    let report = json!({"capability":out.result.feature.capability,"degree":out.degree,
        "rails":rails,"minRemainingMm":out.min_remaining_mm,"removedMm3":out.removed_mm3});
    Ok((out.result.model, report))
}
