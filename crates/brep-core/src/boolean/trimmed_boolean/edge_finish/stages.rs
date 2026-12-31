//! Which edges have to wait for others, and where they are afterwards.
//!
//! Where outer and inner edges meet in one corner, the odd one is finished first. Its new
//! face then leads the others smoothly around the corner. The same goes for a corner of
//! three rounded edges that is not made of planes: there the one across a flat face leads.
use super::super::contacts::nearest;
use super::*;

/// Whether material fills more than half of the space around an edge; none where its
/// faces are smooth.
pub(super) fn is_inner(model: &Model, edge: usize) -> Result<Option<bool>> {
    let [a, b] = beside(model, edge, 0.5)?;
    let rise = dot(a.into, b.outward);
    Ok((rise.abs() > 1e-3).then_some(rise > 0.))
}

/// The edge that leads the two others around a corner of three rounded edges; none where
/// a ball fits.
fn leader(tool: &Tool, runs: &[Run], here: &[usize], vertex: usize) -> Result<Option<usize>> {
    let around = (tool.model.edges.iter())
        .filter(|e| !e.degenerate && e.vertices.contains(&vertex))
        .count();
    if around != 3 || here.len() != 3 {
        return Ok(None);
    }
    let mut flat = true;
    for &i in here {
        for &face in &runs[i].faces {
            flat = flat && tool.site(face)?.carrier.is_plane();
        }
    }
    if flat {
        return Ok(None);
    }
    for &i in here {
        if runs[i].frame.turned {
            continue;
        }
        let end = tool.end(&runs[i], usize::from(runs[i].tips[0] != vertex))?;
        if end.flat && end.turn.abs() > 1. - 1e-12 {
            return Ok(Some(i));
        }
    }
    Ok(None)
}

/// The runs that can be finished now.
pub(super) fn first(tool: &Tool, runs: &[Run], finish: Finish) -> Result<Vec<bool>> {
    let model = tool.model;
    let mut group: Vec<usize> = (0..runs.len()).collect();
    let mut before = Vec::new();
    let vertices: BTreeSet<usize> = runs.iter().flat_map(|r| r.tips).collect();
    for v in vertices {
        let here: Vec<usize> = (0..runs.len())
            .filter(|&i| !runs[i].closed && runs[i].tips.contains(&v))
            .collect();
        let has = |inner: bool| here.iter().any(|&i| runs[i].corner.inner == inner);
        let mixed = has(true) && has(false);
        let lead = if mixed || matches!(finish, Finish::Bevel { .. }) {
            None
        } else {
            leader(tool, runs, &here, v)?
        };
        if let Some(lead) = lead {
            before.extend(here.iter().filter(|i| **i != lead).map(|i| (lead, *i)));
        }
        for (n, &a) in here.iter().enumerate() {
            for &b in &here[n + 1..] {
                let same = runs[a].corner.inner == runs[b].corner.inner;
                if same && ![a, b].map(Some).contains(&lead) {
                    let (from, to) = (group[b], group[a]);
                    (group.iter_mut().filter(|g| **g == from)).for_each(|g| *g = to);
                }
            }
        }
        if !mixed {
            continue;
        }
        let mut count = [0usize; 2];
        for (e, record) in model.edges.iter().enumerate() {
            if !record.degenerate
                && record.vertices.contains(&v)
                && let Some(inner) = is_inner(model, e)?
            {
                count[usize::from(inner)] += 1;
            }
        }
        if count[0] == count[1] {
            return Err(refused(
                "As many inner as outer edges meet in a corner; finish them one after another",
            ));
        }
        let odd = count[1] < count[0];
        for &i in here.iter().filter(|&&i| runs[i].corner.inner == odd) {
            for &j in here.iter().filter(|&&j| runs[j].corner.inner != odd) {
                before.push((i, j));
            }
        }
    }
    let now: Vec<bool> = (group.iter())
        .map(|g| !before.iter().any(|(_, j)| group[*j] == *g))
        .collect();
    if !now.contains(&true) {
        // Those that are the odd ones of some corner and wait at none, one by one.
        let odd: Vec<bool> = (0..runs.len())
            .map(|i| before.iter().any(|b| b.0 == i) && !before.iter().any(|b| b.1 == i))
            .collect();
        let mut used = BTreeSet::new();
        let tips = runs.iter().zip(&odd).filter(|x| *x.1);
        if odd.contains(&true) && tips.flat_map(|x| x.0.tips).all(|v| used.insert(v)) {
            return Ok(odd);
        }
        return Err(refused(
            "Inner and outer edges wait for each other; finish them one after another",
        ));
    }
    Ok(now)
}

/// The edges of `next` that are left of an edge of `model`.
pub(super) fn left_of(model: &Model, next: &Model, edge: usize, near: f64) -> Result<Vec<usize>> {
    let old = &model.edges[edge].curve;
    let mut out = Vec::new();
    for (e, record) in next.edges.iter().enumerate().filter(|(_, r)| !r.degenerate) {
        let [a, b] = record.curve.domain();
        let mut on = true;
        for i in 0..=4 {
            let p = piece_of(&record.curve, a + (b - a) * f64::from(i) / 4.)?;
            on = on && nearest(old, p)?.1 <= near;
        }
        if on {
            out.push(e);
        }
    }
    Ok(out)
}

/// The edges of `next` that lie on an edge of `model` for a part of their length, or it
/// on them.
pub(crate) fn lying_on(model: &Model, next: &Model, edge: usize, near: f64) -> Result<Vec<usize>> {
    let inside = |curve: &Curve, other: &Curve| -> Result<bool> {
        let [a, b] = curve.domain();
        let mut met = 0;
        for i in 1..16 {
            let p = piece_of(curve, a + (b - a) * f64::from(i) / 16.)?;
            met += usize::from(nearest(other, p)?.1 <= near);
        }
        Ok(met >= 3)
    };
    let old = &model.edges[edge].curve;
    let mut out = Vec::new();
    for (e, record) in next.edges.iter().enumerate().filter(|(_, r)| !r.degenerate) {
        if inside(&record.curve, old)? || inside(old, &record.curve)? {
            out.push(e);
        }
    }
    Ok(out)
}

/// The edge of the given body that an edge of a later one is a part of.
pub(super) fn stands_for(given: &Model, now: &Model, edge: usize, near: f64) -> Option<usize> {
    let curve = &now.edges[edge].curve;
    let [a, b] = curve.domain();
    let points = (0..=4)
        .map(|i| piece_of(curve, a + (b - a) * f64::from(i) / 4.).ok())
        .collect::<Option<Vec<V3>>>()?;
    (given.edges.iter()).position(|old| {
        !old.degenerate
            && (points.iter()).all(|p| nearest(&old.curve, *p).is_ok_and(|x| x.1 <= near))
    })
}

/// A refusal after the first edges of a corner are finished. One about an edge that the
/// given body does not have names the edges that still waited.
pub(super) fn late(error: Error, wanted: &BTreeMap<usize, usize>) -> Error {
    let edges = crate::refusal::take_edges(&error).unwrap_or_default();
    if is_cancelled(&error) || !edges.is_empty() {
        return crate::refusal::at_edges(error, edges);
    }
    let error = refused(format!(
        "The new faces cannot go around the corner; leave one of its edges out ({})",
        error.message
    ));
    let edges: BTreeSet<usize> = wanted.values().copied().collect();
    crate::refusal::at_edges(error, edges.into_iter().collect::<Vec<_>>())
}

/// Whether an edge goes on smoothly from one vertex to another within a few edges.
fn runs_to(model: &Model, mut edge: usize, from: usize, to: usize) -> Result<bool> {
    let mut at = from;
    for _ in 0..4 {
        let Some(e) = super::next(model, edge, at)? else {
            return Ok(false);
        };
        let ends = model.edges[e].vertices;
        (edge, at) = (e, if ends[0] == at { ends[1] } else { ends[0] });
        if at == to {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The waiting edges after a stage, with the edges that lead them around the corners
/// finished in it. Every edge comes with the one of `model` that it stands for.
pub(super) fn follow(
    model: &Model,
    next: &Model,
    waiting: &[usize],
    near: f64,
) -> Result<BTreeMap<usize, usize>> {
    let lost = || {
        refused("An edge disappears when the others are finished; finish them one after another")
    };
    let mut out = BTreeMap::new();
    // Vertex and edge of the next body and the old edge.
    let mut tips: BTreeMap<usize, Vec<(usize, usize, usize)>> = BTreeMap::new();
    for &edge in waiting {
        let left = left_of(model, next, edge, near)?;
        if left.is_empty() {
            return Err(crate::refusal::at_edges(lost(), [edge]));
        }
        for v in model.edges[edge].vertices {
            let p = model.vertices[v].point;
            let tip = (left.iter())
                .flat_map(|e| next.edges[*e].vertices.map(|v| (v, *e)))
                .min_by(|a, b| {
                    let far = |v: usize| dist(next.vertices[v].point, p);
                    far(a.0).total_cmp(&far(b.0))
                })
                .ok_or_else(lost)?;
            tips.entry(v).or_default().push((tip.0, tip.1, edge));
        }
        out.extend(left.into_iter().map(|e| (e, edge)));
    }
    for ends in tips.values() {
        for (i, &(a, last, edge)) in ends.iter().enumerate() {
            for &(b, ..) in &ends[i + 1..] {
                // A round around the corner is found again from the edge itself.
                if a == b || runs_to(next, last, a, b)? {
                    continue;
                }
                let link = (next.edges.iter())
                    .position(|e| !e.degenerate && (e.vertices == [a, b] || e.vertices == [b, a]))
                    .ok_or_else(|| crate::refusal::at_edges(lost(), [edge]))?;
                out.entry(link).or_insert(edge);
            }
        }
    }
    Ok(out)
}
