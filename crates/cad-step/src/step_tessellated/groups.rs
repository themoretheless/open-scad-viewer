//! Keep mesh ownership, units, and references to exact topology separate.
//! Analytic faces referred to by a mesh are never reconstructed here.
use super::*;
use triangles::{Budget, optional_link, surface_set};

pub(super) struct Groups {
    pub members: BTreeMap<usize, Vec<usize>>,
    pub names: BTreeMap<usize, String>,
    pub links: BTreeMap<usize, BTreeSet<usize>>,
    pub targets: BTreeMap<usize, usize>,
    pub kinds: BTreeMap<usize, &'static str>,
    pub units: BTreeMap<usize, (f64, Option<f64>)>,
}

impl Groups {
    pub fn read(
        entities: &BTreeMap<usize, Entity>,
        faces: &BTreeMap<usize, StepTessellatedFace>,
        exact: &BTreeSet<usize>,
        diagnostics: &mut Vec<StepTessellatedDiagnostic>,
    ) -> Result<Self> {
        let mut groups = Self {
            members: BTreeMap::new(),
            names: BTreeMap::new(),
            links: BTreeMap::new(),
            targets: BTreeMap::new(),
            kinds: BTreeMap::new(),
            units: BTreeMap::new(),
        };
        let mut used = BTreeSet::new();
        let mut budget = Budget::default();
        for (&id, e) in entities {
            let Value::Call(ty, args) = &e.value else {
                continue;
            };
            if surface_set(ty) {
                groups.members.insert(id, vec![id]);
                groups.names.insert(id, label(args)?);
                groups.kinds.insert(id, "surface-set");
                let f = &faces[&id];
                budget.add(f.positions.len(), f.triangles.len())?;
                used.insert(id);
                continue;
            }
            let solid = ty == "TESSELLATED_SOLID";
            if ty != "TESSELLATED_SHELL" && !solid {
                continue;
            }
            if args.len() != 3 && (solid || args.len() != 2) {
                return Err(refuse(format!("Invalid {ty} #{id} arguments")));
            }
            let targets: &[&str] = if solid {
                &["MANIFOLD_SOLID_BREP", "BREP_WITH_VOIDS"]
            } else {
                &["CLOSED_SHELL", "OPEN_SHELL", "CONNECTED_FACE_SET"]
            };
            if args.len() == 3
                && let Some(target) = optional_link(entities, &args[2], targets)?
            {
                groups.targets.insert(id, target);
            }
            let mut members = Vec::new();
            let mut seen = BTreeSet::new();
            for member in list(&args[1], "STEP tessellation items")? {
                let fid = one_ref(member, "STEP tessellation item")?;
                if !seen.insert(fid) {
                    return Err(refuse("Duplicate STEP tessellation member"));
                }
                let item = call(entities, fid)?.0;
                if matches!(
                    item,
                    "TESSELLATED_EDGE"
                        | "TESSELLATED_CONNECTING_EDGE"
                        | "TESSELLATED_VERTEX"
                        | "CUBIC_BEZIER_TESSELLATED_EDGE"
                        | "CUBIC_TESSELLATED_CONNECTING_EDGE"
                ) {
                    diagnostics.push(diagnostic(
                        StepTessellatedDiagnosticCode::UnsupportedTessellatedEntity,
                        StepTessellatedSeverity::Info,
                        Some(fid),
                        "Non-facet item omitted from the triangle display",
                    ));
                    continue;
                }
                let Some(f) = faces.get(&fid).filter(|_| !surface_set(item)) else {
                    return Err(refuse(format!(
                        "{ty} #{id} references unsupported face #{fid}"
                    )));
                };
                budget.add(f.positions.len(), f.triangles.len())?;
                members.push(fid);
                used.insert(fid);
            }
            if members.is_empty() {
                return Err(refuse("STEP tessellated solid or shell has no faces"));
            }
            groups.members.insert(id, members);
            groups.names.insert(id, label(args)?);
            groups
                .kinds
                .insert(id, if solid { "solid" } else { "shell" });
        }
        for &fid in faces.keys() {
            if !used.contains(&fid) {
                diagnostics.push(diagnostic(
                    StepTessellatedDiagnosticCode::OrphanTessellatedFace,
                    StepTessellatedSeverity::Warning,
                    Some(fid),
                    "Triangulated face has no tessellated shell or solid",
                ));
            }
        }
        groups.bind(entities, faces, exact)?;
        groups.contexts(entities)?;
        Ok(groups)
    }

    fn bind(
        &mut self,
        entities: &BTreeMap<usize, Entity>,
        faces: &BTreeMap<usize, StepTessellatedFace>,
        exact: &BTreeSet<usize>,
    ) -> Result<()> {
        let mut dependents = BTreeMap::<usize, BTreeSet<usize>>::new();
        for (&id, members) in &self.members {
            if let Some(&target) = self.targets.get(&id) {
                dependents.entry(target).or_default().insert(id);
            }
            for &face in members {
                if let Some(target) = faces[&face].geometric_link
                    && call(entities, target).is_ok_and(|(ty, _)| {
                        matches!(ty, "ADVANCED_FACE" | "FACE" | "FACE_SURFACE")
                    })
                {
                    dependents.entry(target).or_default().insert(id);
                }
            }
        }
        if dependents.is_empty() {
            return Ok(());
        }
        // A support surface may be shared by unrelated bodies. Only an
        // actual topological face, shell or solid can imply ownership.
        let mut work = 4_000_000usize;
        for &id in exact {
            let graph = reachable(entities, &[id])?;
            work = work
                .checked_sub(graph.len())
                .ok_or_else(|| refuse("STEP tessellation link work limit"))?;
            for key in graph {
                if let Some(owners) = dependents.get(&key) {
                    work = work
                        .checked_sub(owners.len())
                        .ok_or_else(|| refuse("STEP tessellation link work limit"))?;
                    for &owner in owners {
                        self.links.entry(owner).or_default().insert(id);
                    }
                }
            }
        }
        Ok(())
    }

    fn contexts(&mut self, entities: &BTreeMap<usize, Entity>) -> Result<()> {
        let mut cache = BTreeMap::new();
        for e in entities.values() {
            let Value::Call(kind, args) = &e.value else {
                continue;
            };
            if !matches!(
                kind.as_str(),
                "TESSELLATED_SHAPE_REPRESENTATION" | "SHAPE_REPRESENTATION"
            ) {
                continue;
            }
            let [_, Value::List(items), Value::Ref(ctx)] = args.as_slice() else {
                continue;
            };
            for item in items {
                let Value::Ref(group) = item else { continue };
                if !self.members.contains_key(group) {
                    continue;
                }
                let data = if let Some(&unit) = cache.get(ctx) {
                    unit
                } else {
                    let linked = reachable(entities, &[*ctx])?;
                    let unit = crate::step_interchange_v3::mesh_context(entities, &linked)?;
                    cache.insert(*ctx, unit);
                    unit
                };
                if let Some(prev) = self.units.insert(*group, data)
                    && data != prev
                {
                    return Err(refuse("Conflicting STEP units on a shared tessellation"));
                }
            }
        }
        Ok(())
    }
}

pub(super) fn scaled(face: &StepTessellatedFace, scale: f64) -> Result<StepTessellatedFace> {
    let mut f = face.clone();
    if scale != 1. {
        for x in f.positions.iter_mut().flatten() {
            *x *= scale;
            if !x.is_finite() {
                return Err(refuse("STEP tessellation coordinate overflow"));
            }
        }
    }
    Ok(f)
}
