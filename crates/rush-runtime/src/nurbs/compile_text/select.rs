//! Resolve `if` nodes against the current parameter values.
use super::*;

/// Keep only the nodes reachable through the taken branches; returns them and the resolved root.
pub(super) fn resolve_conditionals(
    nodes: Vec<J>,
    params: &BTreeMap<String, Numeric>,
    root: String,
) -> Result<(Vec<J>, String)> {
    if !nodes.iter().any(|n| s(n, "op") == "if") {
        return Ok((nodes, root));
    }
    let by_id: BTreeMap<String, J> = nodes
        .into_iter()
        .map(|n| (s(&n, "id").to_owned(), n))
        .collect();
    let mut selected = Vec::new();
    let mut found = BTreeSet::new();
    let root = select(&root, 0, &by_id, params, &mut found, &mut selected)?;
    Ok((selected, root))
}

fn select(
    id: &str,
    depth: usize,
    by_id: &BTreeMap<String, J>,
    params: &BTreeMap<String, Numeric>,
    found: &mut BTreeSet<String>,
    selected: &mut Vec<J>,
) -> Result<String> {
    if depth > 64 {
        return Err(text_error(id, "Conditional geometry depth exceeds 64"));
    }
    let node = by_id
        .get(id)
        .ok_or_else(|| text_error(id, "Unknown geometry node"))?;
    if s(node, "op") == "if" {
        let condition = units::scalar(scalar(&node["condition"], params, id, 0)?, id)
            .map_err(|error| text_error(id, &error.message))?;
        return select(
            s(node, if condition != 0.0 { "then" } else { "else" }),
            depth + 1,
            by_id,
            params,
            found,
            selected,
        );
    }
    if !found.insert(id.into()) {
        return Ok(id.into());
    }
    let slot = selected.len();
    selected.push(node.clone());
    let mut n = node.clone();
    if let Some(input) = node["input"].as_str() {
        n["input"] = json!(select(input, depth + 1, by_id, params, found, selected)?)
    }
    if let Some(target) = node["target_geometry"].as_str() {
        n["target_geometry"] = json!(select(target, depth+1, by_id, params, found, selected)?);
    }
    if s(node,"op")=="ribbon_surface" {n["width_law"]=json!(select(s(node,"width_law"),depth+1,by_id,params,found,selected)?);}
    if s(node,"op")=="variable_pipe_surface" {
        n["radius_law"]=json!(select(s(node,"radius_law"),depth+1,by_id,params,found,selected)?);
    }
    if ["progressive_sweep","brep_progressive_sweep","brep_progressive_miter_sweep"].contains(&s(node,"op"))
        && let Some(id)=node["orientation_guide"].as_str(){n["orientation_guide"]=json!(select(id,depth+1,by_id,params,found,selected)?);}
    for reference_key in ["inputs","u_curves","v_curves"] {
    if let Some(inputs) = node[reference_key].as_array() {
        n[reference_key] = J::Array(
            inputs
                .iter()
                .map(|i| {
                    select(
                        i.as_str().unwrap_or(""),
                        depth + 1,
                        by_id,
                        params,
                        found,
                        selected,
                    )
                    .map(J::String)
                })
                .collect::<Result<_>>()?,
        )
    }
    }
    if references::has_trim_loops(node) {
        n["loops"] = J::Array(
            node["loops"]
                .as_array()
                .ok_or_else(|| {
                    text_error(id, "Curve extrusion requires nested curve lists")
                })?
                .iter()
                .map(|wire| {
                    wire.as_array()
                        .ok_or_else(|| {
                            text_error(id, "Curve extrusion requires nested curve lists")
                        })?
                        .iter()
                        .map(|curve| {
                            select(
                                curve.as_str().unwrap_or(""),
                                depth + 1,
                                by_id,
                                params,
                                found,
                                selected,
                            )
                            .map(J::String)
                        })
                        .collect::<Result<Vec<_>>>()
                        .map(J::Array)
                })
                .collect::<Result<_>>()?,
        );
    }
    selected[slot] = n;
    Ok(id.into())
}
