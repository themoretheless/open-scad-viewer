//! Remove an internal planar partition before constructing its circular rim.
use super::{rim_contact_on_affine_plane, Coedge, Model, Result};
use std::collections::{BTreeMap, BTreeSet};

pub(super) fn merge_rim_shards(model: &Model, selected: &[usize]) -> Result<Option<(Model, Vec<usize>)>> {
    if model.shells.len() != 1 || !model.shells[0].closed
        || !model.1.local_tolerances_mm.is_empty()
        || !model.1.sewed_edges.is_empty()
        || model.loops.iter().any(|wire| wire.coedges.iter().any(|c| c.trim().is_some()))
    {
        return Ok(None);
    }
    model.validate()?;
    let shell = &model.shells[0];
    let planar: Vec<_> = shell.faces.iter().filter(|u| {
        let f = &model.faces[u.face];
        f.holes.is_empty()
            && crate::face_domain::affine_support(&f.surface)
            && f.surface.control_points.iter().flatten().all(|p| p[2] == 0.)
            && model.loops[f.outer].coedges.iter().any(|c| selected.contains(&c.edge))
    }).collect();
    for (i, a) in planar.iter().enumerate() {
        for b in &planar[i + 1..] {
            if a.reversed != b.reversed {
                continue;
            }
            let Some(proof) = crate::boundary_hull_contact::planar_quadrant::certify_partition(
                model, [a.face, b.face],
            ) else { continue };
            if let Some(merged) = merge_pair(model, [a.face, b.face], &proof.edges, selected)? {
                return Ok(Some(merged));
            }
        }
    }
    Ok(None)
}

fn merge_pair(
    model: &Model, faces: [usize; 2], seams: &[usize], selected: &[usize],
) -> Result<Option<(Model, Vec<usize>)>> {
    if seams.iter().any(|edge| selected.contains(edge)) {
        return Ok(None);
    }
    let wires = faces.map(|f| model.faces[f].outer);
    // Take the larger original chart as the candidate for both resulting loops.
    let chart_area = |face: usize| {
        let p = &model.faces[face].surface.control_points;
        (p[1][0][0] - p[0][0][0]).abs() * (p[0][1][1] - p[0][0][1]).abs()
    };
    let keep = usize::from(chart_area(faces[1]) > chart_area(faces[0]));
    let chart = &model.faces[faces[keep]].surface;
    let mut next = BTreeMap::new();
    for c in wires.iter().flat_map(|&w| &model.loops[w].coedges)
        .filter(|c| !seams.contains(&c.edge))
    {
        let endpoints = model.edges[c.edge].vertices;
        let [a, b] = if c.reversed { [endpoints[1], endpoints[0]] } else { endpoints };
        let edge = &model.edges[c.edge].curve;
        let directed = if c.reversed { edge.reverse()? } else { edge.clone() };
        let Ok(pcurve) = rim_contact_on_affine_plane(&directed, chart, 1e-9) else {
            return Ok(None);
        };
        if pcurve.control_points.iter().flatten().any(|u| !(0. ..=1.).contains(u))
            || next.insert(a, (b, Coedge::new(c.edge, c.reversed, pcurve))).is_some()
        {
            return Ok(None);
        }
    }
    let mut contours = Vec::new();
    while let Some((&start, _)) = next.first_key_value() {
        let mut end = start;
        let mut contour = Vec::new();
        loop {
            let Some((b, c)) = next.remove(&end) else { return Ok(None) };
            contour.push(c);
            end = b;
            if end == start {
                break;
            }
        }
        contours.push(contour);
    }
    if contours.len() != 2 {
        return Ok(None);
    }
    let uses_rim = |wire: &[Coedge]| wire.iter().any(|c| selected.contains(&c.edge));
    if uses_rim(&contours[0]) == uses_rim(&contours[1]) {
        return Ok(None);
    }
    if uses_rim(&contours[1]) {
        contours.swap(0, 1);
    }
    let mut staged = model.clone();
    staged.0.loops[wires[keep]].coedges = std::mem::take(&mut contours[0]);
    staged.0.loops[wires[1 - keep]].coedges = std::mem::take(&mut contours[1]);
    staged.0.faces[faces[keep]].holes.push(wires[1 - keep]);
    let removed = seams.iter().copied().collect::<BTreeSet<_>>();
    let merged = crate::direct_edit::compact_suppressed_entities(
        &staged, &BTreeSet::from([faces[1 - keep]]), &BTreeSet::new(), &removed, &BTreeSet::new(),
    )?;
    if merged.validate().is_err() {
        return Ok(None);
    }
    let report = crate::face_domain::audit_trim_regions(&merged, 1e-8, 10000, 100000, 1000000)?;
    if !report.all_valid || merged.shell_genus(0) != model.shell_genus(0) {
        return Ok(None);
    }
    let ids = selected.iter().map(|&edge| {
        model.1.edges.get(edge).and_then(|id| merged.1.edges.iter().position(|new| new == id))
    }).collect::<Option<Vec<_>>>();
    Ok(ids.map(|ids| (merged, ids)))
}
