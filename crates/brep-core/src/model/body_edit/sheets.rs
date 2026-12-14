//! Join the index spaces of independent models. A compound makes
//! no geometric unions. Coincident vertices stay distinct until sewing.
use super::append;
use crate::{Error, Model, Result, TopoId};
use std::collections::{BTreeMap, BTreeSet};

type Remap = BTreeMap<TopoId, TopoId>;

fn ids(part: &Model) -> BTreeSet<TopoId> {
    part.identity_groups()
        .into_iter()
        .flat_map(|(_, ids)| ids.iter().copied())
        .chain(part.1.change_set.nodes.keys().copied())
        .chain(
            part.1
                .lineage
                .iter()
                .flat_map(|entry| entry.parents.iter().chain(&entry.children).copied()),
        )
        .collect()
}

fn scope(
    part: &mut Model,
    occurrence: usize,
    domain: &'static str,
    seen: &mut BTreeSet<TopoId>,
) -> Result<Remap> {
    let original = ids(part);
    let mut remap = Remap::new();
    let mut assigned = BTreeSet::new();
    for id in original.intersection(seen) {
        // An occurrence removed by an earlier Boolean may still own the
        // ordinary replacement ID in its history. Keep that history intact.
        let source = id.to_string();
        let replacement = (0..256)
            .find_map(|attempt| {
                let slot = if attempt == 0 {
                    occurrence.to_string()
                } else {
                    format!("{occurrence}/{attempt}")
                };
                let candidate =
                    TopoId::derive(id.kind(), domain, &slot, "source", source.as_bytes());
                (!seen.contains(&candidate)
                    && !original.contains(&candidate)
                    && assigned.insert(candidate))
                .then_some(candidate)
            })
            .ok_or_else(|| crate::invalid("Cannot allocate an unused occurrence identity"))?;
        remap.insert(*id, replacement);
    }
    let topo = &mut part.1;
    for id in topo
        .vertices
        .iter_mut()
        .chain(&mut topo.edges)
        .chain(&mut topo.loops)
        .chain(&mut topo.faces)
        .chain(&mut topo.shells)
        .chain(&mut topo.bodies)
    {
        if let Some(new_id) = remap.get(id) {
            *id = *new_id;
        }
    }
    part.remap_identity_lineage(&remap);
    for id in ids(part) {
        if !seen.insert(id) {
            return Err(crate::invalid("Occurrence identity conflict"));
        }
    }
    Ok(remap)
}

impl Model {
    /// Concatenate independent sheet models, resolving duplicate names by
    /// occurrence. The return maps record exactly which source IDs changed.
    /// A stricter common tolerance is accepted only after revalidation.
    pub fn sheet_compound(parts: Vec<Model>) -> Result<(Model, Vec<Remap>)> {
        if parts.is_empty() || parts.len() > 256 {
            return Err(Error::new(
                "BREP_INVALID_SELECTION",
                "Expected 1..256 sheet models",
            ));
        }
        for part in &parts {
            part.validate()?;
            if !part.bodies.is_empty()
                || part.shells.is_empty()
                || part.shells.iter().any(|shell| shell.closed)
            {
                return Err(Error::new(
                    "BREP_INVALID_SELECTION",
                    "Only standalone open shells can be combined for sewing",
                ));
            }
        }
        Self::join_occurrences(parts, "sheet-compound")
    }

    /// Namespace both current and historical references before decomposing
    /// the operands of a component-wise Boolean.
    pub(crate) fn avoid_occurrence_collisions(&mut self, first: &Model) -> Result<()> {
        scope(self, 1, "solid-boolean", &mut ids(first))?;
        Ok(())
    }

    /// Join verified occurrences in input order without sewing or merging.
    /// Remap both live IDs and history so an edited copy remains addressable.
    pub(crate) fn join_occurrences(
        mut parts: Vec<Model>,
        domain: &'static str,
    ) -> Result<(Model, Vec<Remap>)> {
        let mut seen = BTreeSet::new();
        let mut maps = Vec::with_capacity(parts.len());
        let mut tolerance = f64::INFINITY;
        for (i, part) in parts.iter_mut().enumerate() {
            if !part.persistent_naming_complete() {
                return Err(crate::invalid(
                    "Assembly needs complete topology identities",
                ));
            }
            maps.push(scope(part, i, domain, &mut seen)?);
            tolerance = tolerance.min(part.tolerance_mm);
        }
        let mut parts = parts.into_iter();
        let mut out = parts
            .next()
            .ok_or_else(|| crate::invalid("Empty occurrence list"))?;
        out.tolerance_mm = tolerance;
        for part in parts {
            append(&mut out, &part);
            // The remapped histories are disjoint, including former IDs.
            // Preserve the original provenance of each authored operation.
            out.1.change_set.nodes.extend(&part.1.change_set.nodes);
            out.1
                .change_set
                .changes
                .extend_from_slice(&part.1.change_set.changes);
        }
        out.validate()?;
        Ok((out, maps))
    }
}
