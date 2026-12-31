//! Rounds as whole strips and balls. A corner or a Boolean may have split them, or a strip may
//! lie along two faces of one wall.
use super::*;
use crate::boolean::retained_uv_boolean::split_passing_patch;
use crate::boolean::round_seams::joined_among;
use crate::boolean::trimmed_boolean::nearest;
use crate::features::healing::insert_edge_vertex;

/// Faces of one round that a Boolean or a corner has split, joined again. The chosen faces
/// come back as their places in the new body.
pub(super) fn whole_rounds(model: &Model, seeds: &[usize]) -> Result<Option<(Model, Vec<usize>)>> {
    let radius = |face: usize| match round_carrier(model, face)? {
        AnalyticPrimitive::Sphere { radius, .. } | AnalyticPrimitive::Cylinder { radius, .. } => {
            Some(radius)
        }
        AnalyticPrimitive::Torus { minor_radius, .. } => Some(minor_radius),
        _ => None,
    };
    let mut next: BTreeMap<usize, Vec<[usize; 3]>> = BTreeMap::new();
    for (f, record) in model.faces.iter().enumerate() {
        for &wire in std::iter::once(&record.outer).chain(&record.holes) {
            for (slot, c) in model.loops[wire].coedges.iter().enumerate() {
                next.entry(c.edge).or_default().push([f, wire, slot]);
            }
        }
    }
    let mut known: BTreeMap<usize, Option<f64>> = BTreeMap::new();
    let mut open = seeds.to_vec();
    while let Some(f) = open.pop() {
        let Some(own) = *known.entry(f).or_insert_with(|| radius(f)) else {
            continue;
        };
        for both in next.values().filter(|both| both.iter().any(|u| u[0] == f)) {
            let [one, two] = both[..] else { continue };
            let g = if one[0] == f { two[0] } else { one[0] };
            // Also behind a sharp corner of two rounds, which may be split there.
            if known.contains_key(&g) {
                continue;
            }
            let other = radius(g).filter(|r| (r - own).abs() <= 10. * model.tolerance_mm);
            known.insert(g, other);
            if other.is_some() {
                open.push(g);
            }
        }
    }
    let faces: BTreeSet<usize> = (known.iter())
        .filter(|(_, r)| r.is_some())
        .map(|(f, _)| *f)
        .collect();
    let Some((joined, places)) = joined_among(model, &faces)? else {
        return Ok(None);
    };
    let kept: BTreeSet<usize> = seeds.iter().map(|&f| places[f]).collect();
    Ok(Some((joined, kept.into_iter().collect())))
}

/// Cut strips across where another face of a wall begins, so that each piece has four sides.
pub(super) fn cut_across(model: &Model, found: &Group) -> Result<Model> {
    let near = 10. * model.tolerance_mm;
    let mut now = model.clone();
    for (&face, strip) in &found.strips {
        for (corner, other) in &strip.corners {
            let across = strip_place(model, face, *corner, other[0])?;
            // The cut may end at a corner that is there already.
            let mut best: Option<(f64, usize, f64)> = None;
            let ids: Vec<_> = other.iter().map(|&e| model.1.edges[e]).collect();
            for (e, edge) in now.edges.iter().enumerate() {
                let known = ids.contains(&now.1.edges[e]);
                if !known && e < model.edges.len() {
                    continue;
                }
                let (t, off) = nearest(&edge.curve, across)?;
                if best.is_none_or(|b| off < b.0) {
                    best = Some((off, e, t));
                }
            }
            let Some((_, edge, t)) = best.filter(|b| b.0 <= near) else {
                return Err(refused(
                    "A round between several walls cannot be cut across",
                ));
            };
            let end = (now.edges[edge].vertices.into_iter())
                .find(|&v| dist(now.vertices[v].point, across) <= near);
            let end = match end {
                Some(v) => v,
                None => {
                    now = insert_edge_vertex(&now, edge, t)?;
                    now.vertices.len() - 1
                }
            };
            // Pieces of the strip that are cut off come last.
            let whole = |f: usize| {
                let has = |v: usize| {
                    let wire = &now.loops[now.faces[f].outer].coedges;
                    wire.iter().any(|c| now.edges[c.edge].vertices.contains(&v))
                };
                has(*corner) && has(end)
            };
            let piece = std::iter::once(face)
                .chain(model.faces.len()..now.faces.len())
                .find(|&f| whole(f))
                .ok_or_else(|| refused("A round between several walls cannot be cut across"))?;
            now = split_passing_patch(&now, piece, [*corner, end])?;
        }
    }
    Ok(now)
}

/// The place across a strip from a corner of one side, on the other side.
fn strip_place(model: &Model, face: usize, corner: usize, other: usize) -> Result<[f64; 3]> {
    let record = &model.faces[face];
    let mut from = None;
    let mut to = None;
    for c in &model.loops[record.outer].coedges {
        let [a, b] = c.pcurve.domain();
        let ends = [c.pcurve.evaluate(a)?.point, c.pcurve.evaluate(b)?.point];
        if model.edges[c.edge].vertices[usize::from(c.reversed)] == corner {
            from = Some(ends[0].clone());
        }
        if c.edge == other {
            to = Some(ends);
        }
    }
    let (Some(from), Some([a, b])) = (from, to) else {
        return Err(refused(
            "A round between several walls cannot be cut across",
        ));
    };
    // The parameter that runs along the strip changes along its sides.
    let along = usize::from((a[1] - b[1]).abs() > (a[0] - b[0]).abs());
    let mut at = [a[0], a[1]];
    at[along] = from[along];
    let p = record.surface.evaluate(at[0], at[1])?.point;
    Ok([p[0], p[1], p[2]])
}

/// The chosen faces, with the rounds that meet in a ball in place of the ball.
pub(super) fn strips_at_balls(model: &Model, seeds: &[usize]) -> Result<Vec<usize>> {
    let mut out = BTreeSet::new();
    for &seed in seeds {
        out.insert(seed);
        if !matches!(part(model, seed)?, Part::Ball) {
            continue;
        }
        let wire = &model.loops[model.faces[seed].outer].coedges;
        let rim: BTreeSet<usize> = wire.iter().map(|c| c.edge).collect();
        let mut around = Vec::new();
        for (f, record) in model.faces.iter().enumerate().filter(|(f, _)| *f != seed) {
            let other = &model.loops[record.outer].coedges;
            let Some(at) = other.iter().position(|c| rim.contains(&c.edge)) else {
                continue;
            };
            if let Part::Strip { sides, .. } = part(model, f)?
                && !sides.iter().any(|side| side.contains(&at))
            {
                around.push(f);
            }
        }
        if !around.is_empty() {
            out.remove(&seed);
            out.extend(around);
        }
    }
    Ok(out.into_iter().collect())
}
