//! Revising a step renames what it builds, so later steps would lose the faces and edges they start from.
//! When the revised step still builds a body of the same structure, each name has one counterpart at the
//! same place of that structure, and the later steps are moved to it. The moved steps are saved with the
//! change, so a replay does not repeat the search.
use super::plan::{Plan, Revision};
use super::*;
use std::collections::BTreeMap;

type Names = BTreeMap<String, String>;

/// The two bodies differ in shape only: the same faces, loops, edges and corners meet in the same order.
fn same_structure(a: &Model, b: &Model) -> bool {
    a.vertices.len() == b.vertices.len()
        && a.edges.len() == b.edges.len()
        && a.loops.len() == b.loops.len()
        && a.faces.len() == b.faces.len()
        && a.edges.iter().zip(&b.edges).all(|(x, y)| x.vertices == y.vertices && x.degenerate == y.degenerate)
        && a.loops.iter().zip(&b.loops).all(|(x, y)| {
            x.coedges.len() == y.coedges.len()
                && x.coedges.iter().zip(&y.coedges).all(|(x, y)| (x.edge, x.reversed) == (y.edge, y.reversed))
        })
        && a.faces.iter().zip(&b.faces).all(|(x, y)| {
            (x.outer, &x.holes) == (y.outer, &y.holes)
                && (x.surface.degree_u, x.surface.degree_v) == (y.surface.degree_u, y.surface.degree_v)
        })
}

fn counterparts(old: &Model, new: &Model) -> Names {
    if !same_structure(old, new) {
        return Names::new();
    }
    let lists = [(&old.1.faces, &new.1.faces), (&old.1.edges, &new.1.edges), (&old.1.vertices, &new.1.vertices)];
    let pairs = lists.into_iter().flat_map(|(a, b)| a.iter().zip(b));
    pairs.filter(|(a, b)| a != b).map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// The edit with every renamed face, edge and corner under its new name.
fn renamed(edit: &Value, names: &Names) -> Value {
    if let Some(name) = edit.as_str() {
        return names.get(name).map_or_else(|| edit.clone(), |new| json!(new.as_str()));
    }
    if let Some(list) = edit.as_array() {
        return Value::Array(list.iter().map(|v| renamed(v, names)).collect());
    }
    let mut out = edit.clone();
    if let Some(fields) = edit.as_object() {
        for (key, value) in fields {
            out[key.as_str()] = renamed(value, names);
        }
    }
    out
}

/// Later steps of `plan` that need new names after `change` revises one step, as `{id, edit}` records.
pub(super) fn dependents(plan: &Plan, state: &Revision, stock: &Model, change: &Value) -> Result<Vec<Value>> {
    let revised: String = field(change, "id")?;
    let (mut old, mut new) = (stock.clone(), stock.clone());
    let mut names = Names::new();
    let mut after = false;
    let mut moved = vec![];
    for (step, row) in plan.edits().zip(&state.steps) {
        let (id, edit) = step;
        let skipped = row["suppressed"].as_bool() == Some(true) || row["dangling"].as_bool() == Some(true);
        let next = if id == revised { change["edit"].clone() } else { renamed(edit, &names) };
        if after && next != *edit {
            moved.push(json!({"id":id,"edit":next}));
        }
        after |= id == revised;
        if skipped {
            continue;
        }
        old = perform(&old, edit)?.0;
        new = perform(&new, &next)?.0;
        names = counterparts(&old, &new);
    }
    Ok(moved)
}
