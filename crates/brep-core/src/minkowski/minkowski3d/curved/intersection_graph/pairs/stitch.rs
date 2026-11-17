//! Glue only identical ORIGINAL curve/surface roots, never nearby vertices.
use super::*;
pub(in super::super) fn join(
    pairs: &[OriginalFacePairGraph],
) -> Result<(
    Vec<OriginalRootKey>,
    Vec<OriginalIntersectionArc>,
    Vec<OriginalIntersectionCycle>,
)> {
    let mut vertices = Vec::new();
    let mut index = BTreeMap::new();
    let mut arcs = Vec::new();
    for (pair, p) in pairs.iter().enumerate() {
        for (piece, r) in p.pieces.iter().enumerate() {
            if r.inside != [true, true] {
                continue;
            }
            let mut ends = [0; 2];
            for (i, end) in r.endpoints.iter().enumerate() {
                let GraphEndpoint::Boundary(key) = end else {
                    return Err(fail("active graph lost an original root identity"));
                };
                ends[i] = *index.entry(key.clone()).or_insert_with(|| {
                    let id = vertices.len();
                    vertices.push(key.clone());
                    id
                });
            }
            if ends[0] == ends[1] {
                return Err(fail(
                    "one physical arc cannot close by relabelling its endpoints",
                ));
            }
            arcs.push(OriginalIntersectionArc {
                pair,
                piece,
                vertices: ends,
            });
        }
    }
    let edges = arcs.iter().map(|arc| arc.vertices).collect::<Vec<_>>();
    let cycles = walk_cycles(&edges, vertices.len())?;
    Ok((vertices, arcs, cycles))
}

pub(in super::super) fn walk_cycles(
    edges: &[[usize; 2]],
    vertex_count: usize,
) -> Result<Vec<OriginalIntersectionCycle>> {
    let mut incidence = vec![Vec::new(); vertex_count];
    for (i, a) in edges.iter().enumerate() {
        for &v in a {
            incidence[v].push(i);
        }
    }
    if incidence.iter().any(|u| u.len() != 2) {
        return Err(fail(
            "complete closed-source seam graph needs exactly two actual incident arcs per original root",
        ));
    }
    let mut used = BTreeSet::new();
    let mut cycles = Vec::new();
    for first in 0..edges.len() {
        if used.contains(&first) {
            continue;
        }
        let start = edges[first][0];
        let mut at = start;
        let mut edge = first;
        let mut cycle = Vec::new();
        loop {
            if !used.insert(edge) {
                return Err(fail("seam cycle repeated an already owned physical arc"));
            }
            let e = &edges[edge];
            let forward = e[0] == at;
            if !forward && e[1] != at {
                return Err(fail("seam cycle lost endpoint incidence"));
            }
            cycle.push((edge as i32 + 1) * if forward { 1 } else { -1 });
            at = e[usize::from(forward)];
            if at == start {
                break;
            }
            edge = *incidence[at].iter().find(|&&i| i != edge).unwrap();
        }
        cycles.push(OriginalIntersectionCycle { arcs: cycle });
    }
    Ok(cycles)
}
