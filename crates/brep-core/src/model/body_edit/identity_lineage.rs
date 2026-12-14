//! Restore identity references consistently in STEP, IGES and sheet occurrences.
use crate::{Model, TopoId, TopoKind};
use std::collections::BTreeMap;

/// Rewrites the change set and lineage through `remap`, then re-registers the
/// current topology nodes.
impl Model {
    /// Internal interchange hook. Call after installing all six groups of IDs.
    #[doc(hidden)]
    pub fn remap_identity_lineage(&mut self, remap: &BTreeMap<TopoId, TopoId>) {
        let topo = &mut self.1;
        topo.change_set.nodes = topo
            .change_set
            .nodes
            .iter()
            .map(|(id, kind)| (remap.get(id).copied().unwrap_or(*id), *kind))
            .collect();
        // Generated nodes record their original ID as the occurrence string.
        // Do not leave that transient ID in history after restoring the file ID.
        for change in &mut topo.change_set.changes {
            if change.provenance.operation == "authored-geometry"
                && let [id] = change.children.as_slice()
                && let Some(replacement) = remap.get(id)
                && change.provenance.occurrence == id.to_string()
            {
                change.provenance.occurrence = replacement.to_string();
            }
        }
        let restored = |id: TopoId| remap.get(&id).copied().unwrap_or(id);
        topo.local_tolerances_mm = std::mem::take(&mut topo.local_tolerances_mm)
            .into_iter()
            .map(|(id, value)| (restored(id), value))
            .collect();
        topo.sewed_edges = std::mem::take(&mut topo.sewed_edges)
            .into_iter()
            .map(restored)
            .collect();
        let relations = topo
            .change_set
            .changes
            .iter_mut()
            .map(|c| (&mut c.parents, &mut c.children))
            .chain(
                topo.lineage
                    .iter_mut()
                    .map(|r| (&mut r.parents, &mut r.children)),
            );
        for (parents, children) in relations {
            for id in parents.iter_mut().chain(children.iter_mut()) {
                if let Some(replacement) = remap.get(id) {
                    *id = *replacement;
                }
            }
        }
        for (kind, ids) in [
            (TopoKind::Vertex, topo.vertices.as_slice()),
            (TopoKind::Edge, topo.edges.as_slice()),
            (TopoKind::Loop, topo.loops.as_slice()),
            (TopoKind::Face, topo.faces.as_slice()),
            (TopoKind::Shell, topo.shells.as_slice()),
            (TopoKind::Body, topo.bodies.as_slice()),
        ] {
            topo.change_set
                .nodes
                .extend(ids.iter().copied().map(|id| (id, kind)));
        }
    }
}
