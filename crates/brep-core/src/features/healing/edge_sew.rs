//! Atomic, independently re-proved free-edge sewing and the `freeEdgeSew`
//! stage of `fix_edges_with_sewing`.
//!
//! One operation drops a free (single-use) edge and rewrites its only use onto
//! a chain of one or more other free edges that cover the same curve. A chain
//! of one link is a plain pair; a longer chain is a T-junction, where the use
//! is cut at the chain's interior vertices and sewn in the same step, so no
//! intermediate model with disconnected face fans ever exists. Vertices are
//! never moved: an end vertex of the dropped edge that is a distinct entity is
//! merged into the chain's vertex only when both are within the authorized
//! tolerance. Every candidate is re-proved against the immutable source before
//! it is returned; anything short of a full proof is a typed refusal.

use super::edge_fix::{EDGE_SEW_REFUSED, EdgeFixBudget, check_candidate_count, fail, metric};
use super::edge_split::distance_upper;
use crate::healing_report::{HealingStageReport, HealingStageSkip};
use crate::{ChangeKind, ChangeProvenance, Coedge, Model, TopoId, TopoKind, TopologyChange};
use nurbs_core::{
    Error, Result, curve_partition_agreement, curve_surface_agreement as lift, point_inversion,
};

/// Upper bound on continuous correspondence cells spent by one re-proof.
pub const EDGE_SEW_MAX_CELLS: usize = 100_000;
/// Longest chain of kept edges one dropped edge may be sewn onto.
pub const EDGE_SEW_MAX_CHAIN: usize = 16;
/// Stored pcurve pieces must reproduce the original pcurve within this UV distance.
const PCURVE_PIECE_UV: f64 = 1e-9;

fn refuse(message: impl Into<String>) -> Error {
    fail(EDGE_SEW_REFUSED, message)
}

fn wrap(error: Error) -> Error {
    refuse(format!("{}: {}", error.code, error.message))
}

/// One face-owned use of an edge, with the shell sense of its face.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Use {
    pub(crate) shell: usize,
    pub(crate) face: usize,
    pub(crate) face_reversed: bool,
    pub(crate) wire: usize,
    pub(crate) slot: usize,
}

/// Shell-owned uses of every edge.
pub(crate) fn use_table(model: &Model) -> Result<Vec<Vec<Use>>> {
    let mut table = vec![Vec::new(); model.edges.len()];
    for (shell, shell_model) in model.shells.iter().enumerate() {
        for face_use in &shell_model.faces {
            let Some(face) = model.faces.get(face_use.face) else {
                return Err(refuse("Shell references a missing face"));
            };
            for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                let Some(loop_) = model.loops.get(wire) else {
                    return Err(refuse("Face references a missing loop"));
                };
                for (slot, coedge) in loop_.coedges.iter().enumerate() {
                    let Some(uses) = table.get_mut(coedge.edge) else {
                        return Err(refuse("Coedge references a missing edge"));
                    };
                    uses.push(Use {
                        shell,
                        face: face_use.face,
                        face_reversed: face_use.reversed,
                        wire,
                        slot,
                    });
                }
            }
        }
    }
    Ok(table)
}

/// An edge this module may sew: regular, open, nonperiodic, exactly one use.
fn sewable(model: &Model, table: &[Vec<Use>], edge: usize) -> bool {
    model.edges.get(edge).is_some_and(|edge_model| {
        !edge_model.degenerate
            && !edge_model.curve.periodic
            && edge_model.vertices[0] != edge_model.vertices[1]
            && table[edge].len() == 1
    })
}

/// Indices of nondegenerate edges with exactly one face use.
pub fn free_edges(model: &Model) -> Result<Vec<usize>> {
    let table = use_table(model)?;
    Ok((0..model.edges.len())
        .filter(|&edge| !model.edges[edge].degenerate && table[edge].len() == 1)
        .collect())
}

/// The authorized healing bound of the model, narrowed by every local
/// tolerance of the edges and vertices the operation touches. Never looser
/// than the model tolerance.
fn sew_tolerance(model: &Model, edges: &[usize]) -> Result<f64> {
    let authorized = model
        .tolerance_context()
        .map_err(wrap)?
        .spatial_bounds()
        .absolute_mm;
    let mut tolerance = model.tolerance_mm.min(authorized);
    for &edge in edges {
        let ids = std::iter::once(model.1.edges.get(edge)).chain(
            model.edges[edge]
                .vertices
                .iter()
                .map(|&vertex| model.1.vertices.get(vertex)),
        );
        for id in ids.flatten() {
            if let Some(local) = model.1.local_tolerances_mm.get(id) {
                tolerance = tolerance.min(*local);
            }
        }
    }
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(refuse("Sewing needs a finite positive tolerance"));
    }
    Ok(tolerance)
}

/// Spend one bounded proof call from the shared re-proof budget.
fn remaining(cells: usize) -> Result<usize> {
    if cells >= EDGE_SEW_MAX_CELLS {
        return Err(refuse("Sewing re-proof exhausted its cell budget"));
    }
    Ok(EDGE_SEW_MAX_CELLS - cells)
}

fn structure(dropped: usize, links: &[usize], edges: usize) -> Result<()> {
    let distinct = links
        .iter()
        .enumerate()
        .all(|(index, link)| !links[..index].contains(link));
    if links.is_empty()
        || links.len() > EDGE_SEW_MAX_CHAIN
        || dropped >= edges
        || links.iter().any(|&link| link >= edges || link == dropped)
        || !distinct
    {
        return Err(refuse(format!(
            "Sewing needs one dropped edge and 1..{EDGE_SEW_MAX_CHAIN} distinct other edges"
        )));
    }
    Ok(())
}

/// A sewn chain: the dropped edge, the kept edges in the direction of the
/// dropped curve, and the natural parameters of the dropped curve at the
/// chain's interior vertices. Indices refer to the source model.
#[derive(Clone, Debug, PartialEq)]
pub struct SewnChain {
    pub dropped: usize,
    pub links: Vec<usize>,
    pub cuts: Vec<f64>,
}

fn has_boundary(model: &Model, shell: usize) -> Result<bool> {
    let table = use_table(model)?;
    Ok(table.iter().enumerate().any(|(edge, uses)| {
        !model.edges[edge].degenerate && uses.len() == 1 && uses[0].shell == shell
    }))
}

/// Share of the parameters of a face its two sides at a seam lie apart at least.
const SEAM_APART: f64 = 0.01;

/// Two uses of one loop become a seam when they are the far ends of one face.
/// A slit, whose sides lie on each other on the surface too, does not.
fn own_loop(source: &Model, own: Use, other: Use, links: usize) -> Result<()> {
    if own.wire != other.wire {
        return Ok(());
    }
    let surface = &source.faces[own.face].surface;
    let middle = |at: Use| -> Result<[f64; 2]> {
        let coedge = &source.loops[at.wire].coedges[at.slot];
        source.coedge_uv_sampler(coedge).and_then(|uv| uv(0.5)).map_err(wrap)
    };
    let [a, b] = [middle(own)?, middle(other)?];
    let clock = [&surface.knots_u, &surface.knots_v].map(|k| k[k.len() - 1] - k[0]);
    let apart = (0..2).any(|i| (a[i] - b[i]).abs() > SEAM_APART * clock[i]);
    if links == 1 && apart {
        return Ok(());
    }
    Err(refuse(
        "Sewing two uses of one loop needs explicit seam ownership",
    ))
}

/// Author the candidate. Directions are chosen by the nearer end and nothing
/// here is trusted: `verify_sewn_chain` re-derives every expectation.
fn build(source: &Model, dropped: usize, links: &[usize]) -> Result<(Model, SewnChain, usize)> {
    source.validate().map_err(wrap)?;
    structure(dropped, links, source.edges.len())?;
    let table = use_table(source)?;
    if !sewable(source, &table, dropped) || !links.iter().all(|&link| sewable(source, &table, link))
    {
        return Err(refuse(
            "Sewing needs regular, open, nonperiodic edges with exactly one face use",
        ));
    }
    let count = links.len();
    let edge = &source.edges[dropped];
    let own = table[dropped][0];
    let old = &source.loops[own.wire].coedges[own.slot];
    if old.trim().is_some() || old.pcurve.periodic {
        return Err(refuse(
            "A trimmed or periodic use of the dropped edge is not sewn",
        ));
    }
    let kept_shell = table[links[0]][0].shell;
    if links.iter().any(|&link| table[link][0].shell != kept_shell) {
        return Err(refuse("Chain links belong to different shells"));
    }
    for &link in links {
        own_loop(source, own, table[link][0], count)?;
    }
    let mut touched = links.to_vec();
    touched.push(dropped);
    let tolerance = sew_tolerance(source, &touched)?;

    let [lo, hi] = edge.curve.domain();
    let mut cuts = Vec::with_capacity(count - 1);
    for pair in links.windows(2) {
        let next = source.edges[pair[1]].vertices;
        let shared: Vec<usize> = source.edges[pair[0]]
            .vertices
            .into_iter()
            .filter(|vertex| next.contains(vertex))
            .collect();
        let &[vertex] = shared.as_slice() else {
            return Err(refuse(
                "Consecutive chain links must share exactly one vertex",
            ));
        };
        let inverted = point_inversion::invert_point(
            &edge.curve,
            &source.vertices[vertex].point,
            point_inversion::PointInversionOptions::default(),
        )
        .map_err(wrap)?;
        cuts.push(inverted.parameter);
    }
    let mut nodes = vec![lo];
    nodes.extend(&cuts);
    nodes.push(hi);
    if nodes.iter().any(|node| !node.is_finite()) || nodes.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(refuse(
            "Chain vertices do not project to increasing interior parameters",
        ));
    }
    let mut forward = Vec::with_capacity(count);
    for (index, &link) in links.iter().enumerate() {
        let at = edge.curve.evaluate(nodes[index]).map_err(wrap)?.point;
        let [first, second] = source.edges[link].vertices;
        forward.push(
            crate::distance(&source.vertices[first].point, &at)
                <= crate::distance(&source.vertices[second].point, &at),
        );
    }
    let chain_start = source.edges[links[0]].vertices[usize::from(!forward[0])];
    let chain_end = source.edges[links[count - 1]].vertices[usize::from(forward[count - 1])];
    let mut target: Vec<usize> = (0..source.vertices.len()).collect();
    for (own_vertex, kept) in [(edge.vertices[0], chain_start), (edge.vertices[1], chain_end)] {
        if own_vertex == kept {
            continue;
        }
        if edge.vertices.contains(&kept) {
            return Err(refuse("Chain ends are crossed against the dropped edge"));
        }
        match distance_upper(
            &source.vertices[own_vertex].point,
            &source.vertices[kept].point,
        ) {
            Some(gap) if gap <= tolerance => target[own_vertex] = kept,
            Some(gap) => {
                return Err(refuse(format!(
                    "Endpoint gap {gap} mm exceeds the authorized sewing tolerance {tolerance} mm"
                )));
            }
            None => return Err(refuse("Endpoint gap is not a finite bound")),
        }
    }

    // The use is cut on the same normalized clock as the dropped 3D curve
    // (mirrored for a reversed use), as `split_edge` cuts untrimmed uses.
    let [p0, p1] = old.pcurve.domain();
    let mut stops: Vec<f64> = cuts
        .iter()
        .map(|cut| {
            let fraction = (cut - lo) / (hi - lo);
            let fraction = if old.reversed { 1. - fraction } else { fraction };
            p0 + fraction * (p1 - p0)
        })
        .collect();
    if old.reversed {
        stops.reverse();
    }
    let mut pieces = Vec::with_capacity(count);
    let mut rest = old.pcurve.clone();
    for stop in stops {
        let [head, tail] = rest.split(stop).map_err(wrap)?;
        pieces.push(head);
        rest = tail;
    }
    pieces.push(rest);
    let mut replacements = Vec::with_capacity(count);
    for (slot, piece) in pieces.into_iter().enumerate() {
        let index = if old.reversed { count - 1 - slot } else { slot };
        let reversed = old.reversed ^ !forward[index];
        let other = table[links[index]][0];
        let other_coedge = &source.loops[other.wire].coedges[other.slot];
        if (reversed ^ own.face_reversed) == (other_coedge.reversed ^ other.face_reversed) {
            return Err(refuse(
                "Both free uses traverse the sewn edge in the same direction; the faces are oriented against each other",
            ));
        }
        replacements.push(Coedge::new(links[index], reversed, piece));
    }

    let chain = SewnChain { dropped, links: links.to_vec(), cuts };
    assemble_candidate(source, chain, own, kept_shell, &target, replacements)
}

fn assemble_candidate(source: &Model, chain: SewnChain, own: Use, kept_shell: usize,
    target: &[usize], replacements: Vec<Coedge>) -> Result<(Model, SewnChain, usize)> {
    let dropped = chain.dropped;
    let mut candidate = source.clone();
    candidate.loops[own.wire]
        .coedges
        .splice(own.slot..=own.slot, replacements);
    for edge_model in &mut candidate.edges {
        for vertex in &mut edge_model.vertices {
            *vertex = target[*vertex];
        }
    }
    candidate.edges.remove(dropped);
    let dropped_id = candidate.1.edges.remove(dropped);
    for wire in &mut candidate.loops {
        for coedge in &mut wire.coedges {
            if coedge.edge > dropped {
                coedge.edge -= 1;
            }
        }
    }
    let operation = "heal-free-edge-sew";
    let change = |kind: TopoKind, kept: TopoId, gone: TopoId, role: &str, occurrence: String| {
        TopologyChange {
            kind: ChangeKind::Merge,
            topo_kind: kind,
            parents: vec![kept, gone],
            children: vec![kept],
            provenance: ChangeProvenance {
                operation: operation.into(),
                operand: None,
                occurrence,
            },
            role: role.into(),
            anchor: None,
        }
    };
    let mut changes = Vec::new();
    for vertex in (0..source.vertices.len()).rev() {
        if target[vertex] == vertex {
            continue;
        }
        candidate.vertices.remove(vertex);
        let gone = candidate.1.vertices.remove(vertex);
        for edge_model in &mut candidate.edges {
            for index in &mut edge_model.vertices {
                if *index > vertex {
                    *index -= 1;
                }
            }
        }
        changes.push(change(
            TopoKind::Vertex,
            source.1.vertices[target[vertex]],
            gone,
            "sewn-vertex",
            format!("{dropped}:vertex:{vertex}"),
        ));
    }
    candidate.1.local_tolerances_mm = inherited_limits(source, &chain, target);
    candidate.1.sewed_edges.remove(&dropped_id);
    let kept_ids: Vec<TopoId> = chain.links.iter().map(|&link| source.1.edges[link]).collect();
    for (index, &kept) in kept_ids.iter().enumerate() {
        candidate.1.sewed_edges.insert(kept);
        changes.push(change(
            TopoKind::Edge,
            kept,
            dropped_id,
            "sewn-edge",
            format!("{dropped}:edge:{index}"),
        ));
    }
    candidate.1.lineage.push(crate::TopologyLineageRecord {
        operation: "sew".into(),
        entity_kind: "edge".into(),
        parents: std::iter::once(dropped_id).chain(kept_ids.iter().copied()).collect(),
        children: kept_ids,
    });
    let mut shell = own.shell;
    if own.shell != kept_shell {
        let (keep, gone) = (own.shell.min(kept_shell), own.shell.max(kept_shell));
        if source.bodies.iter().any(|body| {
            std::iter::once(&body.outer_shell)
                .chain(&body.inner_shells)
                .any(|&index| index == keep || index == gone)
        }) {
            return Err(refuse("A shell owned by a body is not merged by sewing"));
        }
        let moved = candidate.shells.remove(gone);
        candidate.shells[keep].faces.extend(moved.faces);
        let gone_id = candidate.1.shells.remove(gone);
        for body in &mut candidate.bodies {
            for index in std::iter::once(&mut body.outer_shell).chain(&mut body.inner_shells) {
                if *index > gone {
                    *index -= 1;
                }
            }
        }
        changes.push(change(
            TopoKind::Shell,
            source.1.shells[keep],
            gone_id,
            "sewn-shell",
            format!("{dropped}:shell:{gone}"),
        ));
        shell = keep;
    }
    candidate.1.change_set.changes.extend(changes);
    Ok((candidate, chain, shell))
}

mod bounded;
pub use bounded::{FreeSewBudget, FreeSewReport, SewProof, SewRecord, VertexMerge, sew_free_edges_bounded};
use bounded::inherited_limits;
mod verification;
pub use verification::verify_sewn_chain;

/// Drop the free edge `dropped` and rewrite its only use onto the free edges
/// `links`, given in the direction of the dropped curve. One link sews a plain
/// pair; several links sew a T-junction by cutting the use at the chain's
/// interior vertices in the same step. No vertex is moved and no new vertex or
/// edge is authored. A shell left without boundary edges is flagged closed
/// when the closed shell validates. Every candidate is re-proved against the
/// source by `verify_sewn_chain`; any failure returns no model.
pub fn sew_edge_chain(model: &Model, dropped: usize, links: &[usize]) -> Result<(Model, SewnChain)> {
    sew_with_cap(model,dropped,links,f64::INFINITY).map(|(model,chain,_)|(model,chain))
}

fn sew_with_cap(model:&Model,dropped:usize,links:&[usize],cap_mm:f64)->Result<(Model,SewnChain,SewProof)> {
    let (candidate, chain, shell) = build(model, dropped, links)?;
    if !candidate.shells[shell].closed && !has_boundary(&candidate, shell)? {
        let mut closed = candidate.clone();
        closed.shells[shell].closed = true;
        if let Ok(proof) = verification::verify_with_cap(model, &chain, &closed,cap_mm) {
            return Ok((closed, chain,proof));
        }
    }
    let proof = verification::verify_with_cap(model, &chain, &candidate,cap_mm)?;
    Ok((candidate, chain, proof))
}

/// A proposed chain. Proposals use the kernel's clearance window so that
/// near misses are reported; only `sew_edge_chain` decides what is sewn.
struct Proposal {
    dropped: usize,
    links: Vec<usize>,
    gap_mm: f64,
    ambiguous: bool,
}
impl Proposal {
    fn indices(&self)->impl Iterator<Item=usize> + '_ {
        std::iter::once(self.dropped).chain(self.links.iter().copied())
    }
}

fn propose(model: &Model, search: &mut usize) -> Result<Vec<Proposal>> {
    let table = use_table(model)?;
    let window = model
        .tolerance_context()
        .map_err(wrap)?
        .spatial_bounds()
        .clear_mm;
    let free: Vec<usize> = (0..model.edges.len())
        .filter(|&edge| sewable(model, &table, edge))
        .collect();
    let point = |vertex: usize| &model.vertices[vertex].point[..];
    let mut proposals = Vec::new();
    for &dropped in &free {
        let edge = &model.edges[dropped];
        let [lo, hi] = edge.curve.domain();
        let (from, to) = (point(edge.vertices[0]), point(edge.vertices[1]));
        let mut links = Vec::new();
        let mut gap = 0_f64;
        let mut ambiguous = false;
        let mut at = None;
        let mut parameter = lo;
        let complete = loop {
            if links.len() >= EDGE_SEW_MAX_CHAIN {
                break false;
            }
            // (score, link, far vertex, interior cut when the chain continues)
            let mut best: Option<(f64, usize, usize, Option<f64>)> = None;
            for &link in &free {
                *search=search.checked_sub(1).ok_or_else(||fail(super::edge_fix::EDGE_FIX_BUDGET,"Free edge search exhausted its pair budget"))?;
                if link == dropped || links.contains(&link) || table[link][0].wire == table[dropped][0].wire {
                    continue;
                }
                let [first, second] = model.edges[link].vertices;
                for (near, far) in [(first, second), (second, first)] {
                    let near_gap = match at {
                        Some(vertex) if near == vertex => 0.,
                        Some(_) => continue,
                        None => crate::distance(point(near), from),
                    };
                    if near_gap > window {
                        continue;
                    }
                    let end_gap = crate::distance(point(far), to);
                    let option = if end_gap <= window {
                        Some((near_gap.max(end_gap), None))
                    } else {
                        point_inversion::invert_point(
                            &edge.curve,
                            point(far),
                            point_inversion::PointInversionOptions::default(),
                        )
                        .ok()
                        .filter(|inverted| {
                            inverted.criteria.distance <= window
                                && inverted.parameter > parameter
                                && inverted.parameter < hi
                        })
                        .map(|inverted| {
                            (near_gap.max(inverted.criteria.distance), Some(inverted.parameter))
                        })
                    };
                    if let Some((score, cut)) = option {
                        ambiguous |= best.is_some();
                        if best.as_ref().is_none_or(|current| score < current.0) {
                            best = Some((score, link, far, cut));
                        }
                    }
                }
            }
            let Some((score, link, far, cut)) = best else {
                break false;
            };
            links.push(link);
            gap = gap.max(score);
            match cut {
                None => break true,
                Some(cut) => {
                    parameter = cut;
                    at = Some(far);
                }
            }
        };
        // A plain pair is found from both sides; the lower index is kept.
        if complete && !(links.len() == 1 && links[0] > dropped) {
            proposals.push(Proposal {
                dropped,
                links,
                gap_mm: gap,
                ambiguous,
            });
        }
    }
    Ok(proposals)
}

/// Sew every provable free-edge chain. After each success the proposals are
/// rebuilt on the staged model, so vertices merged by one pair are shared by
/// the next. Proposals that are still refused when nothing else can be sewn
/// stay in the model untouched and are reported as typed skipped residuals;
/// `remaining` counts the free edges left. Returns the staged model, the stage
/// report and the identities of the kept, sewn edges.
pub(super) fn sew_stage(
    model: &Model,
    budget: EdgeFixBudget,
) -> Result<(Model, HealingStageReport, Vec<TopoId>)> {
    let mut stage = metric("freeEdgeSew");
    let mut staged = model.clone();
    let mut sewn = Vec::new();
    let mut search=usize::MAX;
    loop {
        let proposals = propose(&staged, &mut search)?;
        check_candidate_count(proposals.len(), budget)?;
        stage.skipped_details.clear();
        let mut next = None;
        for proposal in proposals {
            match sew_edge_chain(&staged, proposal.dropped, &proposal.links) {
                Ok((candidate, chain)) => {
                    sewn.extend(chain.links.iter().map(|&link| staged.1.edges[link]));
                    next = Some(candidate);
                    break;
                }
                Err(error) if error.code == EDGE_SEW_REFUSED => {
                    stage.skipped_details.push(HealingStageSkip {
                        entity: staged.1.edges[proposal.dropped],
                        code: error.code.into(),
                        message: error.message,
                        measured_mm: Some(proposal.gap_mm),
                    });
                }
                Err(error) => return Err(error),
            }
        }
        let Some(candidate) = next else {
            break;
        };
        staged = candidate;
        stage.fixed += 1;
    }
    stage.skipped = stage.skipped_details.len();
    stage.remaining = free_edges(&staged)?.len();
    sewn.sort();
    sewn.dedup();
    sewn.retain(|id| staged.1.edges.contains(id));
    Ok((staged, stage, sewn))
}

/// Sew every provable free-edge pair and T-junction of the model; see
/// `fix_edges_with_sewing` for the pipeline form.
pub fn sew_free_edges(model: &Model, budget: EdgeFixBudget) -> Result<(Model, HealingStageReport)> {
    let (staged, stage, _) = sew_stage(model, budget)?;
    Ok((staged, stage))
}
