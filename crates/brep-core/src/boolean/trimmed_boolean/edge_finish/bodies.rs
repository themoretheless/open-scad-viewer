//! A model of several bodies: every edge changes its own body only.
use super::*;
use crate::body_edit::{edit_face, extract};

/// Edges and one face of a body, in the numbering of the model. A body on its own keeps
/// their order.
fn parts(model: &Model, body: usize) -> (Vec<usize>, Option<usize>) {
    let body = &model.bodies[body];
    let mut edges = BTreeSet::new();
    let mut first = None;
    for shell in std::iter::once(&body.outer_shell).chain(&body.inner_shells) {
        for face in &model.shells[*shell].faces {
            first = first.or(Some(face.face));
            let boundary = super::super::nodes::boundary(model, face.face);
            edges.extend(boundary.map(|c| c.edge));
        }
    }
    (edges.into_iter().collect(), first)
}

/// Finish the edges of one body after another.
pub(super) fn finish(model: &Model, edges: &[usize], finish: Finish) -> Result<FinishedEdges> {
    let mut out = model.clone();
    let mut runs = Vec::new();
    let mut lineage = ChangeSet::default();
    let mut left: BTreeSet<usize> = edges.iter().copied().collect();
    for body in 0..model.bodies.len() {
        let (own, face) = parts(model, body);
        let local: Vec<usize> = (0..own.len()).filter(|&i| left.remove(&own[i])).collect();
        let (false, Some(_)) = (local.is_empty(), face) else {
            continue;
        };
        let others: Vec<Model> = (0..model.bodies.len())
            .filter(|&other| other != body)
            .map(|other| extract(&out, other).0)
            .collect();
        // The numbers of the faces have changed with the bodies before.
        let face = parts(&out, body)
            .1
            .ok_or_else(|| refused("A body has no faces"))?;
        out = edit_face(&out, face, |part, _| {
            let done = finish_body(part, &local, finish, &others)
                .map_err(|e| crate::refusal::renumber_edges(e, |i| own.get(i).copied()))?;
            runs.extend(done.runs.into_iter().map(|run| FinishedRun {
                edges: run.edges.iter().map(|&i| own[i]).collect(),
                ..run
            }));
            lineage.nodes.extend(&done.model.1.change_set.nodes);
            (lineage.changes).extend(done.model.1.change_set.changes.iter().cloned());
            Ok(done.model)
        })?;
    }
    if !left.is_empty() {
        return Err(refused("Choose an edge of the body"));
    }
    lineage.nodes.extend(&out.1.change_set.nodes);
    lineage.validate()?;
    out.1.change_set = lineage;
    Ok(FinishedEdges { model: out, runs })
}

/// Material that fills an inner corner must not run into another body.
pub(super) fn hits_none(fill: &Model, others: &[Model]) -> Result<()> {
    let reach = |m: &Model| {
        let all = m.edges.iter().map(|e| super::super::nodes::reach(&e.curve));
        all.fold(([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]), |r, e| {
            let low = std::array::from_fn(|k| r.0[k].min(e.0[k]));
            (low, std::array::from_fn(|k| r.1[k].max(e.1[k])))
        })
    };
    let (low, high) = reach(fill);
    for other in others {
        let (from, to) = reach(other);
        if (0..3).any(|k| from[k] > high[k] || to[k] < low[k]) {
            continue;
        }
        let shared = boolean_by_faces(fill, other, "intersection");
        if shared.is_ok_and(|m| m.bodies.is_empty()) {
            continue;
        }
        return Err(refused("The new face runs into another body"));
    }
    Ok(())
}
