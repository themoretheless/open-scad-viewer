//! Merge by cancellation of complete, opposite edge uses. Components are
//! computed from edge incidence before cancellation, so an unrelated island
//! can never become an input to another component's provenance.
use super::*;
use crate::boolean_robustness::UvEquivalence;
use nurbs_core::surface_injectivity::compare_parameterizations;

pub(crate) fn align_chart(
    source: &Model,
    staged: &mut Model,
    index: usize,
    target: &Surface,
    map: UvEquivalence,
) -> Result<()> {
    let face = &source.faces[index];
    for id in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
        let wire = &mut staged.loops[id].coedges;
        for c in wire.iter_mut() {
            if !super::cancellation::whole_use(source, c) {
                return Err(refused("UV alignment needs full original edge intervals"));
            }
            for uv in &mut c.pcurve.control_points {
                let p = <[f64; 2]>::try_from(uv.as_slice())
                    .map_err(|_| refused("Expected two UV coordinates"))?;
                let xy = map.second_to_first(&face.surface, target, p);
                if !xy.iter().all(|x| x.is_finite()) {
                    return Err(refused("Common carrier coordinates are unrepresentable"));
                }
                uv.copy_from_slice(&xy);
            }
            if map.opposite_normals {
                c.reversed = !c.reversed;
                c.pcurve = c.pcurve.reverse()?;
            }
        }
        if map.opposite_normals {
            wire.reverse();
        }
    }
    if map.opposite_normals {
        for usage in staged
            .shells
            .iter_mut()
            .flat_map(|s| &mut s.faces)
            .filter(|u| u.face == index)
        {
            usage.reversed = !usage.reversed;
        }
    }
    staged.faces[index].surface = target.clone();
    Ok(())
}

pub(crate) fn record_face_merge(
    source: &Model,
    model: &mut Model,
    selected: &[usize],
    index: usize,
) -> Result<()> {
    let mut parents = selected
        .iter()
        .map(|&i| source.1.faces[i])
        .collect::<Vec<_>>();
    parents.sort_unstable();
    parents.dedup();
    if parents.len() != selected.len() || parents.len() < 2 {
        return Err(refused("A merge needs distinct persistent face identities"));
    }
    let old = model.1.faces[index];
    // A split followed by a merge can recover a former geometric signature.
    // Reusing that ancestor as a new child would close a lineage cycle.
    let occurrence = parents
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("/");
    let child = TopoId::derive(
        old.kind(),
        "merge-carrier-faces",
        &occurrence,
        "face",
        old.to_string().as_bytes(),
    );
    model.1.faces[index] = child;
    if let Some(local) = model.1.local_tolerances_mm.remove(&old) {
        model.1.local_tolerances_mm.insert(child, local);
    }
    model
        .1
        .lineage
        .retain(|r| !r.children.contains(&old) || source.1.lineage.contains(r));
    model
        .1
        .lineage
        .extend(face_lineage(parents.clone(), vec![child]));
    model.refresh_change_set(&[source]);
    if !model.1.change_set.changes.iter().any(|c| {
        c.kind == crate::ChangeKind::Merge && c.parents == parents && c.children == [child]
    }) {
        return Err(refused(
            "The face merge does not have an acyclic source relation",
        ));
    }
    model
        .1
        .change_set
        .validate()
        .map_err(|e| refused(e.to_string()))
}

fn components(m: &Model, selected: &BTreeSet<usize>) -> Vec<Vec<usize>> {
    let mut uses = BTreeMap::<usize, usize>::new();
    let mut neighbors = BTreeMap::<usize, Vec<usize>>::new();
    for &i in selected {
        let f = &m.faces[i];
        for wire in std::iter::once(&f.outer).chain(&f.holes) {
            for c in &m.loops[*wire].coedges {
                if let Some(j) = uses.insert(c.edge, i) {
                    neighbors.entry(i).or_default().push(j);
                    neighbors.entry(j).or_default().push(i);
                }
            }
        }
    }
    let mut result = vec![];
    let mut remaining = selected.clone();
    while let Some(first) = remaining.pop_first() {
        let mut group = vec![first];
        let mut i = 0;
        while i < group.len() {
            for &j in neighbors.get(&group[i]).into_iter().flatten() {
                if remaining.remove(&j) {
                    group.push(j);
                }
            }
            i += 1;
        }
        if group.len() > 1 {
            group.sort_unstable();
            result.push(group);
        }
    }
    result
}

pub(super) fn certify(loops: &[Vec<Coedge>], tol: f64) -> Result<usize> {
    let parts = loops
        .iter()
        .map(|w| w.iter().map(|c| c.pcurve.clone()).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let p = crate::profile_certificate::certify(&parts, tol)?;
    let mut outer = None;
    for (i, (&depth, &sign)) in p.nesting_depth.iter().zip(&p.orientation).enumerate() {
        match (depth, sign) {
            (0, 1) if outer.is_none() => outer = Some(i),
            (1, -1) => {}
            _ => {
                return Err(refused(
                    "An edge-connected face group must have one outer loop and disjoint holes",
                ));
            }
        }
    }
    outer.ok_or_else(|| refused("Missing outer boundary in merged UV region"))
}

/// Merge all edge-connected groups among the selected faces. Knot grids
/// and chart directions may differ when the normalized rational functions
/// coincide. Unselected and isolated faces are copied without re-fitting.
pub fn merge_same_surface_uv_faces_with_limits(
    source: &Model,
    selected: &[usize],
    limits: SameSurfaceUvLimits,
) -> Result<Model> {
    validate_staged(source)?;
    let chosen: BTreeSet<_> = selected.iter().copied().collect();
    if chosen.len() != selected.len()
        || !(2..=64).contains(&chosen.len())
        || chosen.iter().any(|&i| i >= source.faces.len())
    {
        return Err(refused("Select 2 to 64 distinct existing faces"));
    }
    let first = *chosen
        .first()
        .ok_or_else(|| refused("Missing canonical face"))?;
    let target = &source.faces[first].surface;
    let mut staged = source.clone();
    let count = chosen
        .iter()
        .map(|&i| &source.faces[i])
        .flat_map(|f| std::iter::once(&f.outer).chain(&f.holes))
        .map(|&w| source.loops[w].coedges.len())
        .sum::<usize>();
    let mut left = limits.max_work.min(cad_predicates::MAX_WORK);
    if count > limits.max_segments.min(8192)
        || !limits.tolerance_uv.is_finite()
        || limits.tolerance_uv <= 0.
        || left < (count as u64).saturating_pow(2)
    {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Insufficient same-carrier work or segment allowance",
        ));
    }
    left -= (count as u64).pow(2);
    for &i in &chosen {
        if &source.faces[i].surface != target {
            let proof = compare_parameterizations(target, &source.faces[i].surface, 100_000, left)?;
            let map = proof
                .mapping
                .ok_or_else(|| refused("Selected surfaces do not share an exact chart"))?;
            left = left
                .checked_sub(proof.exact_work)
                .ok_or_else(|| refused("Chart work allowance exceeded"))?;
            align_chart(source, &mut staged, i, target, map)?;
        }
        sole_face_use(&staged, i)?;
        let f = &staged.faces[i];
        let wires = std::iter::once(&f.outer)
            .chain(&f.holes)
            .map(|&j| staged.loops[j].coedges.clone())
            .collect::<Vec<_>>();
        if certify(&wires, limits.tolerance_uv)? != 0 {
            return Err(refused(
                "An original outer loop has the wrong nesting depth",
            ));
        }
    }
    validate_staged(&staged)?;
    let groups = components(&staged, &chosen);
    if groups.is_empty() {
        return Err(refused(
            "No complete internal seam joins the selected faces",
        ));
    }
    let mut result = source.clone();
    let mut removed = BTreeSet::new();
    for group in &groups {
        let sense = sole_face_use(&staged, group[0])?.reversed;
        let shell = staged
            .shells
            .iter()
            .position(|s| s.faces.iter().any(|u| u.face == group[0]))
            .ok_or_else(|| refused("A selected face has no shell use"))?;
        if !group.iter().all(|&i| {
            staged.shells[shell]
                .faces
                .iter()
                .any(|u| u.face == i && u.reversed == sense)
        }) {
            return Err(refused(
                "Connected faces must share a shell and a material normal",
            ));
        }
        let (mut rings, _) = cancel_seams(&staged, group)?;
        let outer = certify(&rings, limits.tolerance_uv)?;
        rings.swap(0, outer);
        let start = result.loops.len();
        result
            .loops
            .extend(rings.into_iter().map(|coedges| Loop { coedges }));
        result.faces[group[0]] = Face {
            surface: target.clone(),
            outer: start,
            holes: (start + 1..result.loops.len()).collect(),
        };
        for u in &mut result.shells[shell].faces {
            if u.face == group[0] {
                u.reversed = sense;
            }
        }
        removed.extend(group.iter().skip(1).copied());
    }
    finish(source, result, &groups, &removed)
}

pub(super) fn finish(
    source: &Model,
    mut result: Model,
    groups: &[Vec<usize>],
    removed: &BTreeSet<usize>,
) -> Result<Model> {
    // Keep each original 3D boundary edge with its original neighbor.
    let mut new = vec![0; result.faces.len()];
    let mut loops = vec![];
    let mut faces = vec![];
    for (i, mut f) in std::mem::take(&mut result.faces).into_iter().enumerate() {
        if removed.contains(&i) {
            continue;
        }
        for w in std::iter::once(&mut f.outer).chain(f.holes.iter_mut()) {
            loops.push(result.loops[*w].clone());
            *w = loops.len() - 1;
        }
        new[i] = faces.len();
        faces.push(f);
    }
    result.faces = faces;
    result.loops = loops;
    for s in &mut result.shells {
        s.faces.retain(|u| !removed.contains(&u.face));
        for u in &mut s.faces {
            u.face = new[u.face];
        }
    }
    compact_edges(&mut result)?;
    result.inherit_topology_ids(&[source]);
    for group in groups {
        record_face_merge(source, &mut result, group, new[group[0]])?;
    }
    validate_staged(&result)?;
    Ok(result)
}

/// Compact in input order. Each surviving use must resolve through
/// its parent index, even after rim splitting or a pole collapse.
pub(super) fn compact_edges(model: &mut Model) -> Result<()> {
    let mut edge_map = vec![None; model.edges.len()];
    for c in model.loops.iter().flat_map(|w| &w.coedges) {
        *edge_map
            .get_mut(c.edge)
            .ok_or_else(|| refused("Loop references a missing edge"))? = Some(0);
    }
    let mut vertex_map = vec![None; model.vertices.len()];
    let mut edges = Vec::new();
    for (i, e) in std::mem::take(&mut model.edges).into_iter().enumerate() {
        if edge_map[i].is_some() {
            edge_map[i] = Some(edges.len());
            for v in e.vertices {
                *vertex_map
                    .get_mut(v)
                    .ok_or_else(|| refused("Edge references a missing vertex"))? = Some(0);
            }
            edges.push(e);
        }
    }
    for c in model.loops.iter_mut().flat_map(|w| &mut w.coedges) {
        c.edge = edge_map[c.edge].ok_or_else(|| refused("Missing retained edge"))?;
    }
    let mut vertices = Vec::new();
    for (i, v) in std::mem::take(&mut model.vertices).into_iter().enumerate() {
        if vertex_map[i].is_some() {
            vertex_map[i] = Some(vertices.len());
            vertices.push(v);
        }
    }
    for e in &mut edges {
        for v in &mut e.vertices {
            *v = vertex_map[*v].ok_or_else(|| refused("Missing retained vertex"))?;
        }
    }
    model.edges = edges;
    model.vertices = vertices;
    Ok(())
}
