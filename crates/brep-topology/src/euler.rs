//! Atomic Euler operators over the existing indexed B-rep representation.
//!
//! These operators edit incidence only; callers supply the curve geometry for
//! newly created or merged edges. Every operation revalidates the complete
//! candidate, so invalid incidence, non-manifold links, NaN coordinates and
//! resource-limit violations never publish a partial edit.
use super::*;

pub const EULER_INVALID_OPERATION: &str = "BREP_EULER_INVALID_OPERATION";
pub const EULER_UNSUPPORTED: &str = "BREP_EULER_UNSUPPORTED";

fn euler_invalid(message: impl Into<String>) -> Error {
    Error::new(EULER_INVALID_OPERATION, message)
}

fn euler_unsupported(message: impl Into<String>) -> Error {
    Error::new(EULER_UNSUPPORTED, message)
}

fn require_euler(ok: bool, message: &'static str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(euler_invalid(message))
    }
}

fn coedge_start<V>(
    model: &Model<impl Sized, impl Sized, impl Sized, V>,
    edge: usize,
    reversed: bool,
) -> usize {
    model.edges[edge].vertices[usize::from(reversed)]
}

fn path_between<P: Clone>(coedges: &[Coedge<P>], from: usize, to: usize) -> Vec<Coedge<P>> {
    let mut path = Vec::new();
    let mut index = from;
    while index != to {
        path.push(coedges[index].clone());
        index = (index + 1) % coedges.len();
    }
    path
}

fn without_at<P: Clone>(coedges: &[Coedge<P>], removed: usize) -> Vec<Coedge<P>> {
    (1..coedges.len())
        .map(|offset| coedges[(removed + offset) % coedges.len()].clone())
        .collect()
}

mod vertex;

impl<C: Clone, S: Clone, P: Clone> Model<C, S, P> {
    /// Split one hole-free face by an edge between two loop vertices (MEF).
    /// The new face is appended to the same shell with the same face reversal.
    pub fn make_edge_face(
        &self,
        face: usize,
        first_coedge: usize,
        second_coedge: usize,
        curve: C,
        pcurve: P,
    ) -> Result<Self> {
        self.split_outer(
            face,
            [first_coedge, second_coedge],
            curve,
            [pcurve.clone(), pcurve],
            None,
        )
    }

    /// MEF with a caller-certified partition of the inner loops. The two
    /// pcurves run in traversal order, forward and reverse respectively.
    /// `second_holes` contains loop indices owned by the appended face.
    pub fn make_edge_face_with_holes(
        &self,
        face: usize,
        positions: [usize; 2],
        curve: C,
        pcurves: [P; 2],
        second_holes: &[usize],
    ) -> Result<Self> {
        self.split_outer(face, positions, curve, pcurves, Some(second_holes))
    }

    fn split_outer(
        &self,
        face: usize,
        [first_coedge, second_coedge]: [usize; 2],
        curve: C,
        [forward, reverse]: [P; 2],
        ownership: Option<&[usize]>,
    ) -> Result<Self> {
        self.validate_topology()?;
        let original = self
            .faces
            .get(face)
            .ok_or_else(|| euler_invalid("MEF references an unknown face"))?;
        if !original.holes.is_empty() && ownership.is_none() {
            return Err(euler_unsupported(
                "MEF hole redistribution requires face-domain ownership evidence",
            ));
        }
        let moved = ownership.unwrap_or_default();
        let selected: std::collections::BTreeSet<_> = moved.iter().copied().collect();
        let (second_holes, first_holes): (Vec<_>, Vec<_>) = original
            .holes
            .iter()
            .copied()
            .partition(|id| selected.contains(id));
        require_euler(
            moved.len() == selected.len() && selected.len() == second_holes.len(),
            "MEF hole ownership lists a duplicate or foreign loop",
        )?;
        let loop_ = &self.loops[original.outer];
        require_euler(
            first_coedge < loop_.coedges.len()
                && second_coedge < loop_.coedges.len()
                && first_coedge != second_coedge,
            "MEF requires two distinct coedge positions",
        )?;
        let first = &loop_.coedges[first_coedge];
        let second = &loop_.coedges[second_coedge];
        let start = coedge_start(self, first.edge, first.reversed);
        let end = coedge_start(self, second.edge, second.reversed);
        require_euler(start != end, "MEF requires distinct vertices")?;
        let first_path = path_between(&loop_.coedges, first_coedge, second_coedge);
        let second_path = path_between(&loop_.coedges, second_coedge, first_coedge);
        require_euler(
            !first_path.is_empty() && !second_path.is_empty(),
            "MEF produced an empty face boundary",
        )?;

        let mut next = self.clone();
        let new_edge = next.edges.len();
        let new_loop = next.loops.len();
        let new_face = next.faces.len();
        next.edges.push(Edge {
            degenerate: false,
            vertices: [start, end],
            curve,
        });
        let mut first_loop = first_path;
        first_loop.push(Coedge::new(new_edge, true, reverse));
        let mut second_loop = vec![Coedge::new(new_edge, false, forward)];
        second_loop.extend(second_path);
        next.loops[original.outer].coedges = first_loop;
        next.faces[face].holes = first_holes;
        next.loops.push(Loop {
            coedges: second_loop,
        });
        next.faces.push(Face {
            surface: original.surface.clone(),
            outer: new_loop,
            holes: second_holes,
        });
        for shell in &mut next.shells {
            if let Some(position) = shell.faces.iter().position(|use_| use_.face == face) {
                let reversed = shell.faces[position].reversed;
                shell.faces.insert(
                    position + 1,
                    FaceUse {
                        face: new_face,
                        reversed,
                    },
                );
            }
        }
        next.validate_topology()?;
        Ok(next)
    }

    /// Remove an edge shared by two hole-free faces and join their outer loops
    /// (KEF), the inverse of MEF.
    pub fn kill_edge_face(&self, edge: usize) -> Result<Self> {
        self.join_outer(edge, false)
    }

    /// KEF for two regions in a common chart whose union has been certified
    /// by the geometry layer. All inner loops survive as individual loops.
    pub fn kill_edge_face_with_holes(&self, edge: usize) -> Result<Self> {
        self.join_outer(edge, true)
    }

    fn join_outer(&self, edge: usize, certified: bool) -> Result<Self> {
        self.validate_topology()?;
        require_euler(edge < self.edges.len(), "KEF references an unknown edge")?;
        require_euler(
            !self.edges[edge].degenerate,
            "KEF cannot remove a pole edge",
        )?;
        let uses: Vec<(usize, usize, usize)> = self
            .faces
            .iter()
            .enumerate()
            .flat_map(|(face_index, face)| {
                std::iter::once(face.outer)
                    .chain(face.holes.iter().copied())
                    .map(move |loop_index| (face_index, loop_index))
            })
            .flat_map(|(face_index, loop_index)| {
                self.loops[loop_index]
                    .coedges
                    .iter()
                    .enumerate()
                    .filter_map(move |(position, coedge)| {
                        (coedge.edge == edge).then_some((face_index, loop_index, position))
                    })
            })
            .collect();
        require_euler(
            uses.len() == 2 && uses[0].0 != uses[1].0,
            "KEF requires one edge use in each of two distinct faces",
        )?;
        if !certified
            && uses.iter().any(|&(face, loop_index, position)| {
                !self.faces[face].holes.is_empty()
                    || self.loops[loop_index].coedges[position].trim().is_some()
            })
        {
            return Err(euler_unsupported(
                "KEF requires hole-free faces and untrimmed removed coedges",
            ));
        }
        let (keep_face, keep_loop, keep_position) = uses[0];
        let (kill_face, kill_loop, kill_position) = uses[1];
        require_euler(
            keep_loop == self.faces[keep_face].outer && kill_loop == self.faces[kill_face].outer,
            "KEF only merges outer loops",
        )?;
        require_euler(
            self.loops[keep_loop].coedges[keep_position].reversed
                != self.loops[kill_loop].coedges[kill_position].reversed,
            "KEF requires opposite traversals of the removed edge",
        )?;
        for shell in &self.shells {
            let orientation = |face| {
                shell
                    .faces
                    .iter()
                    .find(|f| f.face == face)
                    .map(|f| f.reversed)
            };
            require_euler(
                orientation(keep_face) == orientation(kill_face),
                "KEF requires matching shell ownership and orientation",
            )?;
        }
        let mut merged = without_at(&self.loops[keep_loop].coedges, keep_position);
        merged.extend(without_at(&self.loops[kill_loop].coedges, kill_position));
        require_euler(merged.len() >= 2, "KEF produced an empty face boundary")?;

        let mut next = self.clone();
        next.loops[keep_loop].coedges = merged;
        next.faces[keep_face]
            .holes
            .extend_from_slice(&self.faces[kill_face].holes);
        next.faces[keep_face].holes.sort_unstable();
        next.loops.remove(kill_loop);
        next.faces.remove(kill_face);
        next.edges.remove(edge);
        for face_ in &mut next.faces {
            for loop_index in std::iter::once(&mut face_.outer).chain(&mut face_.holes) {
                if *loop_index > kill_loop {
                    *loop_index -= 1;
                }
            }
        }
        for shell in &mut next.shells {
            shell.faces.retain_mut(|use_| {
                if use_.face == kill_face {
                    return false;
                }
                if use_.face > kill_face {
                    use_.face -= 1;
                }
                true
            });
        }
        for coedge in next.loops.iter_mut().flat_map(|loop_| &mut loop_.coedges) {
            if coedge.edge > edge {
                coedge.edge -= 1;
            }
        }
        next.validate_topology()?;
        Ok(next)
    }
}
