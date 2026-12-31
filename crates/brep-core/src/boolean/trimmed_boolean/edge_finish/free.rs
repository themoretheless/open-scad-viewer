//! Round or bevel edges beside free surfaces, or edges that are neither straight nor arcs.
//!
//! A ball rolls along the edge and touches both faces beside it. Its places are solved for
//! one by one across the edge and fitted, so the new face is a spline with arcs across it.
//! It is put into the body in place: both faces are trimmed where the ball leaves them, and
//! the edges that came to the old one end there. An open end is closed by the face across it.
use super::*;
use crate::boolean::trimmed_boolean::contacts::heading;
use crate::features::direct_edit::replace::section::{closed, domains, unrolled};
use crate::features::direct_edit::replace::spline::fit_beside;
use nurbs_core::surface::Surface;

mod law;
mod roll;
mod spine;
mod weave;
pub(crate) use weave::{first_contact, newly_touching, stands_free, tangled};
use law::Law;
use roll::{Across, Roller, Side, Station};
use spine::Spine;

/// Fitted curves stay within these shares of the tolerance of the body.
const FIT: [f64; 3] = [0.05, 0.5, 5.];
/// The tolerance of the new body against that of its curves: later operations lay the
/// curves on their faces again within a tenth of the former.
const ROOM: f64 = 20.;

/// Where the new face leaves one side at an edge that came to the spine there.
#[derive(Clone, Debug)]
struct Crossing {
    /// Joint of the spine.
    joint: usize,
    side: usize,
    edge: usize,
    /// The end of that edge at the spine.
    end: usize,
    /// How much of the edge goes away.
    share: f64,
    point: V3,
    clock: f64,
}

/// A place where the new face is divided, or an open end of it.
#[derive(Clone, Debug)]
struct Split {
    clock: f64,
    points: [Option<V3>; 2],
}

/// A chain of smooth edges with its sides.
struct Chain<'m> {
    spine: Spine<'m>,
    carriers: BTreeMap<usize, Carrier>,
    finish: Finish,
    law: Law,
    inner: bool,
}

/// The new body and the edges that were finished.
pub(super) struct Finished {
    pub(super) model: Model,
    pub(super) run: FinishedRun,
    /// Places along the lines where the new face leaves both sides, inside of the edge.
    pub(super) lines: [Vec<V3>; 2],
}

/// Finish the chain of an edge.
pub(super) fn finish(
    model: &Model,
    edge: usize,
    finish: Finish,
    guard: &mut BudgetGuard,
) -> Result<Finished> {
    let own = |e: Error| {
        if e.code == REPLACE_UNSUPPORTED && !is_cancelled(&e) {
            too_far()
        } else {
            e
        }
    };
    let chain = Chain::new(model, edge, finish).map_err(own)?;
    let crossings = chain.crossings().map_err(own)?;
    let mut last = None;
    for share in FIT {
        match weave::weave(&chain, &crossings, share * model.tolerance_mm, guard) {
            Err(e) if e.code == REPLACE_UNSUPPORTED && !is_cancelled(&e) => last = Some(e),
            Err(e) if is_cancelled(&e) || e.code == "BREP_EDGE_FINISH_REFUSED" => return Err(e),
            Err(e) => {
                return Err(refused(format!(
                    "The new face does not fit into the body; choose a slightly different size ({})",
                    e.message
                )));
            }
            Ok(model) => {
                return Ok(Finished {
                    model,
                    lines: chain.lines()?,
                    run: FinishedRun {
                        edges: chain.spine.links.iter().map(|l| l.edge).collect(),
                        inner: chain.inner,
                        closed: chain.spine.closed,
                    },
                });
            }
        }
    }
    let why = last.map_or_else(String::new, |e| format!(" ({})", e.message));
    Err(refused(format!(
        "The new face could not be fitted to the faces beside the edge{why}"
    )))
}

impl<'m> Chain<'m> {
    fn new(model: &'m Model, edge: usize, finish: Finish) -> Result<Self> {
        let spine = Spine::new(model, edge)?;
        let mut inner = None;
        for link in &spine.links {
            for s in [0., 0.5, 1.] {
                let [a, b] = beside(model, link.edge, s)?;
                let rise = dot(a.into, b.outward);
                if rise.abs() <= 1e-3 {
                    return Err(refused("The faces are already smooth at the edge"));
                }
                if inner.is_some_and(|i| i != (rise > 0.)) {
                    return Err(refused(
                        "The edge turns from an outer to an inner one; it cannot be finished at once",
                    ));
                }
                inner = Some(rise > 0.);
            }
        }
        let mut carriers = BTreeMap::new();
        for link in &spine.links {
            for side in &link.uses {
                if carriers.contains_key(&side.face) {
                    continue;
                }
                let mut surface = model.faces[side.face].surface.clone();
                for axis in 0..2 {
                    if closed(&surface)[axis] {
                        surface = unrolled(&surface, axis)?;
                    }
                }
                carriers.insert(side.face, Carrier::new(&surface)?);
            }
        }
        Ok(Self {
            law: Law::new(&spine, edge, finish)?,
            spine,
            carriers,
            finish,
            inner: inner.unwrap_or(false),
        })
    }

    fn roller(&self, faces: [usize; 2]) -> Roller<'_> {
        Roller {
            spine: &self.spine,
            sides: faces.map(|face| Side {
                carrier: &self.carriers[&face],
                out: if face_reversed(self.spine.model, face) {
                    -1.
                } else {
                    1.
                },
            }),
            law: &self.law,
            across: match self.finish {
                Finish::Bevel { .. } => Across::Flat,
                Finish::Smooth { .. } => Across::Blend,
                Finish::Round { .. } | Finish::Taper { .. } => Across::Arc,
            },
            inner: self.inner,
        }
    }

    fn lines(&self) -> Result<[Vec<V3>; 2]> {
        const N: u32 = 16;
        let mut out = [Vec::new(), Vec::new()];
        for link in &self.spine.links {
            let roller = self.roller(link.uses.map(|u| u.face));
            let mut known = None;
            for i in 0..N {
                let s = link.start + link.length * (f64::from(i) + 0.5) / f64::from(N);
                let here = roller.station(s, known.as_ref())?;
                for (line, p) in out.iter_mut().zip(here.contacts) {
                    line.push(p);
                }
                known = Some(here);
            }
        }
        Ok(out)
    }

    /// Edges at a joint that are not of the chain, with their ends there.
    fn leaving(&self, joint: usize) -> Vec<(usize, usize)> {
        let model = self.spine.model;
        let v = self.spine.joint(joint);
        let own = |e: usize| self.spine.links.iter().any(|l| l.edge == e);
        let mut out = Vec::new();
        for (e, record) in model.edges.iter().enumerate() {
            for end in 0..2 {
                if !record.degenerate && !own(e) && record.vertices[end] == v {
                    out.push((e, end));
                }
            }
        }
        out
    }

    /// The faces of both sides before and after a joint.
    fn around(&self, joint: usize) -> [Option<[usize; 2]>; 2] {
        let (links, n) = (&self.spine.links, self.spine.links.len());
        let faces = |i: usize| links[i].uses.map(|u| u.face);
        let before = match (joint, self.spine.closed) {
            (0, false) => None,
            (0, true) => Some(faces(n - 1)),
            _ => Some(faces(joint - 1)),
        };
        [before, (joint < n).then(|| faces(joint))]
    }

    /// Every edge that comes to the chain, with the place where it ends from now on.
    fn crossings(&self) -> Result<Vec<Crossing>> {
        let model = self.spine.model;
        let joints = self.spine.links.len() + usize::from(!self.spine.closed);
        let on =
            |face: usize, e: usize| super::super::nodes::boundary(model, face).any(|c| c.edge == e);
        let many = || {
            refused(
                "Another edge or a seam ends in a corner of this edge; the new face cannot go on there",
            )
        };
        let mut out = Vec::new();
        for joint in 0..joints {
            let [before, after] = self.around(joint);
            let mut found: [Vec<Crossing>; 2] = [Vec::new(), Vec::new()];
            let leaving = self.leaving(joint);
            for &(edge, end) in &leaving {
                let either = [before, after].into_iter().flatten();
                let sides: Vec<usize> = (0..2)
                    .filter(|&k| either.clone().all(|f| on(f[k], edge)))
                    .collect();
                let &[side] = &sides[..] else {
                    return Err(many());
                };
                let clock = self.spine.clock(joint);
                for faces in [before, after].into_iter().flatten() {
                    let curve = &model.edges[edge].curve;
                    let (share, point, clock) =
                        self.roller(faces).crossing(side, (curve, end), clock)?;
                    found[side].push(Crossing {
                        joint,
                        side,
                        edge,
                        end,
                        share,
                        point,
                        clock,
                    });
                }
            }
            let open = before.is_none() || after.is_none();
            if open {
                if found.iter().any(|f| f.len() != 1) {
                    let last = self.spine.links.len();
                    let ends = [0, last].map(|i| self.spine.joint(i));
                    if ends[0] == ends[1] {
                        return Err(refused(
                            "The edge comes back to its start in a sharp corner; its new face cannot meet itself there",
                        ));
                    }
                    return Err(refused(
                        "The edge does not end at one face; finish the other edges there first",
                    ));
                }
                out.extend(found.into_iter().flatten());
                continue;
            }
            // Seams of both sides: the first one still sees the other side before the joint.
            match [&found[0][..], &found[1][..]] {
                [[], []] => {}
                [[a, b], []] | [[], [a, b]] => {
                    let late = f64::midpoint(a.clock, b.clock) > self.spine.clock(joint);
                    out.push(if late { b.clone() } else { a.clone() });
                }
                [[a, b], [c, d]] => {
                    let pair = if a.clock <= d.clock { [a, d] } else { [b, c] };
                    out.extend(pair.map(Clone::clone));
                }
                _ => return Err(many()),
            }
        }
        Ok(out)
    }
}
