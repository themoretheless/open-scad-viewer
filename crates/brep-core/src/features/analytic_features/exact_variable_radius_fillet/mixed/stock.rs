use super::*;

pub(super) struct Stock {
    pub frame: PrismFrame,
    pub profile: Vec<Point>,
    pub laws: Vec<Option<law::Corner>>,
}

fn supports(
    m: &Model,
    edge: usize,
    corners: &[usize],
    previous: usize,
    next: usize,
) -> Result<[usize; 2]> {
    let mut pair = [None; 2];
    for (f, face) in m.faces.iter().enumerate() {
        let wire = &m.loops[face.outer].coedges;
        if !wire.iter().any(|c| c.edge == edge) {
            continue;
        }
        if wire.len() != 4 {
            return Err(denied("Expected quadrilateral side supports"));
        }
        for (i, k) in [previous, next].iter().enumerate() {
            if wire
                .iter()
                .any(|c| m.edges[c.edge].vertices.iter().any(|&v| corners[v] == *k))
                && pair[i].replace(f).is_some()
            {
                return Err(denied("Ambiguous side support incidence"));
            }
        }
    }
    match pair {
        [Some(a), Some(b)] if a != b => Ok([a, b]),
        _ => Err(denied(
            "Expected two adjacent faces for the selected original edge",
        )),
    }
}

pub(super) fn prepare(
    m: &Model,
    edits: &[PrismFinish],
    ids: &BTreeSet<usize>,
    count: usize,
) -> Result<Stock> {
    let &first = ids
        .first()
        .ok_or_else(|| denied("Empty finish selection"))?;
    if !(5..=130).contains(&m.faces.len())
        || m.edges
            .iter()
            .any(|e| e.degenerate || e.curve.degree != 1 || e.curve.control_points.len() != 2)
        || m.faces
            .iter()
            .any(|f| !f.holes.is_empty() || f.surface.degree_u != 1 || f.surface.degree_v != 1)
    {
        return Err(denied(
            "Use a single convex straight prism with 3..128 unpartitioned sides",
        ));
    }
    crate::operations::convex_planes(m)?;
    audit_solid(m)?;
    let frame = prism_frame(m, first)?;
    let profile = matched_prism_profile(m, &frame, true)?;
    let n = profile.len();
    if m.faces.len() != n + 2 || m.vertices.len() != n * 2 || m.edges.len() != 3 * n {
        return Err(denied(
            "Ambiguous cap, side or corner partitions on the source prism",
        ));
    }
    // The general recognition route admits imprinted caps. Here every
    // original vertex must match one and only one unmodified prism corner
    // to within a small fraction of the unchanged model tolerance.
    let fit = m.tolerance_mm / 16.;
    let mut seen = vec![[false; 2]; n];
    let mut corners = Vec::with_capacity(n * 2);
    for &[x, y, z] in &frame.local_vertices {
        let mut matches = profile
            .iter()
            .enumerate()
            .filter(|(_, p)| length([x, y], **p) <= fit);
        let (k, _) = matches
            .next()
            .ok_or_else(|| denied("Misaligned prism rails"))?;
        let top = usize::from((z - frame.z1).abs() <= fit);
        if matches.next().is_some()
            || top == 0 && (z - frame.z0).abs() > fit
            || std::mem::replace(&mut seen[k][top], true)
        {
            return Err(denied(
                "Prism vertices do not pair uniquely across the end planes",
            ));
        }
        corners.push(k);
    }
    rounded_longitudinal_edges(m, &frame, &profile, ids)?;
    let mut laws: Vec<_> = (0..n).map(|_| None).collect();
    for edit in edits {
        let index = edit.edge();
        let [a, b] = m.edges[index].vertices;
        let i = corners[a];
        if i != corners[b] || laws[i].is_some() {
            return Err(denied("Expected distinct parallel longitudinal edges"));
        }
        let (prev, next) = ((i + n - 1) % n, (i + 1) % n);
        let sides = supports(m, index, &corners, prev, next)?;
        let reverse = frame.local_vertices[a][2] > frame.local_vertices[b][2];
        let toward = [prev, next].map(|k| unit(profile[i], profile[k]));
        laws[i] = Some(law::Corner::new(
            edit, count, reverse, sides, toward, frame.tol,
        )?);
    }
    Ok(Stock {
        frame,
        profile,
        laws,
    })
}
