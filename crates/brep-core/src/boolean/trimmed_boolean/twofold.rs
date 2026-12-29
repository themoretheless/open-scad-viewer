//! Edges where material of a result comes together from two sides. Such an edge
//! has four faces; it becomes two edges, one for the material on each side, so
//! that two bodies may touch along a line, a circle or at a point. A body that
//! would touch itself there is refused.
use super::*;

const ALONG: &str = "The result would hold together along a line";

/// An edge with its copy, or a face with an edge that touches it.
pub(super) enum Seam {
    Copies(usize, usize),
    Touch { face: usize, edge: usize },
}

/// A use of an edge: loop, place in it, solid, and whether it runs backwards
/// along the boundary of the result.
#[derive(Clone, Copy)]
struct Use {
    at: [usize; 2],
    side: usize,
    back: bool,
}

/// Give both sides of a common edge their own edge. `faces` holds the solid of
/// every face so far and whether its use is reversed.
pub(super) fn part(
    asm: &mut Assembler<'_>,
    faces: &[(usize, bool)],
    operation: &str,
) -> Result<Vec<Seam>> {
    let mut uses = vec![Vec::new(); asm.edges.len()];
    for (face, &(side, reversed)) in asm.faces.iter().zip(faces) {
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            for (i, c) in asm.loops[wire].coedges.iter().enumerate() {
                let back = c.reversed ^ reversed;
                let at = [wire, i];
                uses[c.edge].push(Use { at, side, back });
            }
        }
    }
    let mut out = Vec::new();
    for (edge, uses) in uses.iter().enumerate() {
        if uses.len() <= 2 || asm.edges[edge].degenerate {
            continue;
        }
        let one = uses[0];
        // Solids that stay apart keep their own faces together; what is cut out
        // of one by the other lies between a face of each.
        let near = |u: &Use| (u.side == one.side) == (operation == "union");
        let pair: Vec<&Use> = (uses[1..].iter())
            .filter(|u| near(u) && u.back != one.back)
            .collect();
        let [other] = pair[..] else {
            return Err(unsupported("The faces at a common edge do not pair up"));
        };
        let rest: Vec<&Use> = (uses[1..].iter()).filter(|u| u.at != other.at).collect();
        if uses.len() != 4 || rest[0].back == rest[1].back {
            return Err(unsupported("The faces at a common edge do not pair up"));
        }
        let copy = asm.edges.len();
        asm.edges.push(asm.edges[edge].clone());
        for u in rest {
            asm.loops[u.at[0]].coedges[u.at[1]].edge = copy;
        }
        out.push(Seam::Copies(edge, copy));
    }
    let copies = out.len();
    out.extend(corners(asm, &out[..copies])?);
    Ok(out)
}

/// Give every piece of the boundary that hangs together by edges its own
/// vertices.
fn corners(asm: &mut Assembler<'_>, copies: &[Seam]) -> Result<Vec<Seam>> {
    let mut parent: Vec<usize> = (0..asm.edges.len()).collect();
    for face in &asm.faces {
        let first = asm.loops[face.outer].coedges[0].edge;
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            for c in &asm.loops[wire].coedges {
                let (a, b) = (find(&mut parent, first), find(&mut parent, c.edge));
                parent[a] = b;
            }
        }
    }
    for seam in copies {
        if let Seam::Copies(a, b) = *seam
            && find(&mut parent, a) == find(&mut parent, b)
        {
            return Err(unsupported(ALONG));
        }
    }
    let mut out = Vec::new();
    let mut owner = vec![None; asm.vertices.len()];
    let mut own: BTreeMap<[usize; 2], usize> = BTreeMap::new();
    for e in 0..asm.edges.len() {
        let root = find(&mut parent, e);
        for k in 0..2 {
            let v = asm.edges[e].vertices[k];
            let (first, edge) = *owner[v].get_or_insert((root, e));
            if first == root {
                continue;
            }
            let copy = *own.entry([v, root]).or_insert_with(|| {
                out.push(Seam::Copies(edge, e));
                asm.vertices.push(asm.vertices[v].clone());
                asm.vertices.len() - 1
            });
            asm.edges[e].vertices[k] = copy;
        }
    }
    Ok(out)
}

pub(super) fn find(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// Refuse a body that touches itself along a seam.
pub(super) fn settle(model: &Model, seams: &[Seam]) -> Result<()> {
    if seams.is_empty() {
        return Ok(());
    }
    let mut body = vec![usize::MAX; model.faces.len()];
    for (b, record) in model.bodies.iter().enumerate() {
        for &s in std::iter::once(&record.outer_shell).chain(&record.inner_shells) {
            for used in &model.shells[s].faces {
                body[used.face] = b;
            }
        }
    }
    let mut of_edge = vec![usize::MAX; model.edges.len()];
    for (f, face) in model.faces.iter().enumerate() {
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            for c in &model.loops[wire].coedges {
                of_edge[c.edge] = body[f];
            }
        }
    }
    for seam in seams {
        let [a, b] = match *seam {
            Seam::Copies(a, b) => [of_edge[a], of_edge[b]],
            Seam::Touch { face, edge } => [body[face], of_edge[edge]],
        };
        if a == b {
            return Err(unsupported(ALONG));
        }
    }
    Ok(())
}
