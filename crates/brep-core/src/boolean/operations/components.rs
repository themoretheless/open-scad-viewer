//! Regularized CSG on independent components. Build the bipartite graph
//! conservatively: an edge may be dropped only for a proved positive gap.
//! Distinct parts retain their original shells, trims and local tolerances.
use crate::{Model, Result, body_edit, clearance, solid_audit::audit_measured_solid};

fn split(model: &Model) -> Result<Vec<Model>> {
    audit_measured_solid(model)?;
    (0..model.bodies.len())
        .map(|i| {
            let (part, _) = body_edit::extract(model, i);
            part.validate()?;
            Ok(part)
        })
        .collect()
}

pub(super) fn combine(
    a: &Model,
    b: &Model,
    operation: &str,
    retry_seams: bool,
) -> Result<Option<Model>> {
    // Each source is a set of independently owned bodies. Only the second
    // source may need renaming, including the history of a transformed copy.
    let mut second = b.clone();
    second.avoid_occurrence_collisions(a)?;
    // Bodies of one source that overlap have no meaning for any later way.
    let (left, right) = (split(a)?, split(&second)?);
    let tolerance = a.tolerance_mm.max(b.tolerance_mm);
    let Some(neighbors) = clearance::possible_contacts(&left, &right, tolerance)? else {
        return Ok(None);
    };
    let keeps_right = matches!(operation, "union" | "xor");
    let mut used = vec![false; right.len()];
    for adjacent in &neighbors {
        // Intersection distributes over both inputs. A difference may reuse
        // the same tool across any number of independent stock bodies.
        if operation != "intersection" && adjacent.len() > 1 {
            return Ok(None);
        }
        for &j in adjacent {
            if std::mem::replace(&mut used[j], true) && keeps_right {
                return Ok(None);
            }
        }
    }
    let mut fragments = Vec::new();
    for (part, adjacent) in left.into_iter().zip(neighbors) {
        if adjacent.is_empty() {
            if operation != "intersection" {
                fragments.push(part);
            }
        } else {
            for j in adjacent {
                // Strictly fewer bodies: both operands here are singletons.
                let changed =
                    super::boolean::boolean_impl(&part, &right[j], operation, retry_seams)?;
                if !changed.is_empty() {
                    fragments.push(changed);
                }
            }
        }
    }
    if keeps_right {
        fragments.extend(
            right
                .into_iter()
                .zip(used)
                .filter_map(|(part, used)| (!used).then_some(part)),
        );
    }
    let mut out = Model::empty(tolerance)?;
    let mut joints = body_edit::Joints::new();
    for part in &fragments {
        out.tolerance_mm = out.tolerance_mm.max(part.tolerance_mm);
        body_edit::append_at(&mut out, part, &mut joints);
    }
    let mut history = vec![a, &second];
    history.extend(fragments.iter());
    out.refresh_change_set(&history);
    out.validate_continuous(200_000)?;
    audit_measured_solid(&out)?;
    Ok(Some(out))
}
