//! Shell ownership changes only body identities. Regenerating all geometry
//! names here would discard edge tolerances, sewing evidence and edit history.
use super::{Model, Result, refused};
use crate::{ChangeKind, ChangeProvenance, TopoId, TopoKind, TopologyChange};

pub(super) fn assign(model: &mut Model, source: &Model) -> Result<()> {
    let mut names = Vec::with_capacity(model.bodies.len());
    let topo = &mut model.1;
    let shell_id = |i: usize| {
        topo.shells
            .get(i)
            .copied()
            .ok_or_else(|| refused("Missing shell identity"))
    };
    for body in &model.0.bodies {
        // Inner-shell ordering carries no material meaning.
        let mut cavities = body.inner_shells.clone();
        cavities.sort_unstable();
        let mut matches = source.bodies.iter().enumerate().filter(|(_, old)| {
            if old.outer_shell != body.outer_shell {
                return false;
            }
            let mut old_cavities = old.inner_shells.clone();
            old_cavities.sort_unstable();
            old_cavities == cavities
        });
        if let Some((i, _)) = matches.next()
            && matches.next().is_none()
            && let Some(id) = source.1.bodies.get(i)
        {
            names.push(*id);
            continue;
        }
        let outer = shell_id(body.outer_shell)?.to_string();
        let mut inside = cavities
            .into_iter()
            .map(shell_id)
            .collect::<Result<Vec<_>>>()?;
        inside.sort_unstable();
        let signature = inside
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("/");
        let id = TopoId::derive(
            TopoKind::Body,
            "material-ownership",
            &outer,
            "even-odd",
            signature.as_bytes(),
        );
        if !topo.change_set.nodes.contains_key(&id) {
            topo.change_set.nodes.insert(id, TopoKind::Body);
            topo.change_set.changes.push(TopologyChange {
                kind: ChangeKind::Generated,
                topo_kind: TopoKind::Body,
                parents: vec![],
                children: vec![id],
                provenance: ChangeProvenance {
                    operation: "material-ownership".into(),
                    operand: None,
                    occurrence: id.to_string(),
                },
                role: "even-odd body".into(),
                anchor: Some(outer),
            });
        }
        names.push(id);
    }
    topo.bodies = names;
    model
        .validate()
        .map_err(|_| refused("Repaired shell ownership failed topology or boundary validation"))?;
    Ok(())
}
