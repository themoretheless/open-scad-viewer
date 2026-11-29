//! Atomic, independently re-proved edge split and the requested-split stage
//! of `fix_edges`.
//!
//! Untrimmed nonperiodic uses go through the authored partition kernel.
//! Trimmed windows, periodic curves/pcurves and same-wire seam uses go through
//! the shared-edge partition, which owns exact trim-relation transfer and seam
//! lifts. Either candidate is then re-proved here against the immutable source
//! before it is returned; anything short of a full proof is a typed refusal.

use super::edge_fix::{
    EDGE_FIX_INCOMPLETE, EDGE_SPLIT_REFUSED, EdgeFixBudget, check_candidate_count, fail, metric,
};
use crate::feature_ops::edge_partition as shared;
use crate::healing_report::{HealingStageReport, HealingStageSkip};
use crate::{Coedge, Model, TopoId};
use nurbs_core::{
    Error, Result, curve_partition_agreement, curve_surface_agreement as lift,
    interval_eval::Interval as I,
};

/// Upper bound on continuous correspondence cells spent by one edge split and
/// again by its independent re-proof.
pub const EDGE_SPLIT_MAX_CELLS: usize = 100_000;
/// Stored pcurve children must rejoin within this UV distance.
const PCURVE_JOIN_UV: f64 = 1e-9;
/// Relative slack for the summed child trim windows on the 3D clock.
const TRIM_COVERAGE_RELATIVE: f64 = 1e-12;

fn refuse(message: impl Into<String>) -> Error {
    fail(EDGE_SPLIT_REFUSED, message)
}

fn wrap(error: Error) -> Error {
    refuse(format!("{}: {}", error.code, error.message))
}

#[derive(Clone, Copy)]
struct Use {
    face: usize,
    wire: usize,
}

/// Face-owned uses of one edge in loop order; orphan-loop uses are refused.
fn edge_uses(model: &Model, edge: usize) -> Result<Vec<Use>> {
    let mut uses = Vec::new();
    for (face, face_model) in model.faces.iter().enumerate() {
        for wire in std::iter::once(face_model.outer).chain(face_model.holes.iter().copied()) {
            let Some(loop_) = model.loops.get(wire) else {
                return Err(refuse("Face references a missing loop"));
            };
            for coedge in &loop_.coedges {
                if coedge.edge == edge {
                    uses.push(Use { face, wire });
                }
            }
        }
    }
    let total = model
        .loops
        .iter()
        .flat_map(|wire| &wire.coedges)
        .filter(|coedge| coedge.edge == edge)
        .count();
    if uses.is_empty() || uses.len() != total {
        return Err(refuse(
            "Split edge needs face-owned uses and no use in an unowned loop",
        ));
    }
    Ok(uses)
}

fn edge_tolerance(model: &Model, edge: usize) -> f64 {
    model
        .1
        .edges
        .get(edge)
        .and_then(|id| model.1.local_tolerances_mm.get(id))
        .copied()
        .unwrap_or(model.tolerance_mm)
        .min(model.tolerance_mm)
}

/// Outward-rounded Euclidean distance; None when it is not a finite bound.
pub(super) fn distance_upper(a: &[f64], b: &[f64]) -> Option<f64> {
    if a.len() != 3 || b.len() != 3 {
        return None;
    }
    let mut squared = I::point(0.);
    for axis in 0..3 {
        let delta = I::point(a[axis]).sub(I::point(b[axis])).ok()?;
        squared = squared.add(delta.mul(delta).ok()?).ok()?;
    }
    let upper = squared.hi.max(0.).sqrt().next_up();
    upper.is_finite().then_some(upper)
}

/// Spend one bounded proof call from the shared re-proof budget.
fn remaining(cells: usize) -> Result<usize> {
    if cells >= EDGE_SPLIT_MAX_CELLS {
        return Err(refuse("Split re-proof exhausted its cell budget"));
    }
    Ok(EDGE_SPLIT_MAX_CELLS - cells)
}

/// Re-prove one stored child use; returns its trim-window length on the 3D
/// clock (zero when the child carries no window).
fn reprove_use(
    source: &Model,
    candidate: &Model,
    use_: Use,
    old: &Coedge,
    child: &Coedge,
    tolerance: f64,
    cells: &mut usize,
) -> Result<f64> {
    let surface = &source.faces[use_.face].surface;
    let curve = &candidate.edges[child.edge].curve;
    let full = lift::verify(
        curve,
        &child.pcurve,
        surface,
        child.reversed,
        tolerance,
        remaining(*cells)?,
    )
    .map_err(wrap)?;
    *cells += full.cells;
    if full.status != lift::Status::WithinTolerance {
        return Err(refuse(
            "Stored child use does not lift onto its original support",
        ));
    }
    let Some(trim) = child.trim() else {
        return Ok(0.);
    };
    let Some(authored) = old.trim() else {
        return Err(refuse("Split invented a trim window on an untrimmed use"));
    };
    let inside = |window: [f64; 2], domain: [f64; 2]| {
        window
            .iter()
            .all(|value| value.is_finite() && domain[0] <= *value && *value <= domain[1])
    };
    if !inside(trim.curve_parameter, curve.domain())
        || !inside(trim.pcurve_parameter, child.pcurve.domain())
    {
        return Err(refuse("Child trim window leaves its stored child domains"));
    }
    let lifts =
        crate::boundary_agreement::periodic_lifts(surface, &child.pcurve, trim.pcurve_parameter)
            .map_err(wrap)?;
    if lifts != trim.periodic_lift {
        return Err(refuse(
            "Child trim window carries a wrong periodic seam lift",
        ));
    }
    let nodes: [[f64; 2]; 2] =
        std::array::from_fn(|end| [trim.curve_parameter[end], trim.pcurve_parameter[end]]);
    let window = lift::verify_parameter_correspondence(
        curve,
        &child.pcurve,
        surface,
        &nodes,
        child.reversed,
        tolerance,
        remaining(*cells)?,
    )
    .map_err(wrap)?;
    *cells += window.cells;
    if window.status != lift::Status::WithinTolerance {
        return Err(refuse("Child trim window correspondence is unproven"));
    }
    let length = trim.curve_parameter[1] - trim.curve_parameter[0];
    if !(length * (authored.curve_parameter[1] - authored.curve_parameter[0]) > 0.) {
        return Err(refuse(
            "Child trim window reverses the authored clock direction",
        ));
    }
    Ok(length.abs())
}

/// Independent admission of a split candidate against the immutable source:
/// topology bookkeeping, the stored vertex, both 3D children against the
/// original curve, every child use against its original support surface and
/// every transferred trim window (domain, seam lift, correspondence, coverage).
fn reprove(
    source: &Model,
    edge: usize,
    parameter: f64,
    candidate: &Model,
    children: [usize; 2],
    vertex: usize,
) -> Result<()> {
    let original = &source.edges[edge];
    let uses = edge_uses(source, edge)?;
    let tolerance = edge_tolerance(source, edge);
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(refuse("Split needs a finite positive edge tolerance"));
    }
    if candidate.edges.len() != source.edges.len() + 1
        || candidate.vertices.len() != source.vertices.len() + 1
        || children != [edge, source.edges.len()]
        || vertex != source.vertices.len()
        || candidate.faces != source.faces
        || candidate.loops.len() != source.loops.len()
        || candidate.shells != source.shells
        || candidate.bodies != source.bodies
        || candidate.tolerance_mm != source.tolerance_mm
    {
        return Err(refuse(
            "Split candidate changed more than one edge and its uses",
        ));
    }
    for (index, old) in source.edges.iter().enumerate() {
        if index != edge && candidate.edges[index] != *old {
            return Err(refuse("Split candidate modified an unrelated edge"));
        }
    }
    if candidate.vertices[..source.vertices.len()] != source.vertices[..] {
        return Err(refuse("Split candidate moved an existing vertex"));
    }
    let [lo, hi] = original.curve.domain();
    let low = &candidate.edges[children[0]];
    let high = &candidate.edges[children[1]];
    if low.degenerate
        || high.degenerate
        || low.vertices != [original.vertices[0], vertex]
        || high.vertices != [vertex, original.vertices[1]]
        || low.curve.domain() != [lo, parameter]
        || high.curve.domain() != [parameter, hi]
    {
        return Err(refuse(
            "Split children do not form the original chain on the original clock",
        ));
    }
    let expected = original.curve.evaluate(parameter).map_err(wrap)?.point;
    match distance_upper(&expected, &candidate.vertices[vertex].point) {
        Some(distance) if distance <= tolerance => {}
        _ => {
            return Err(refuse(
                "Split vertex is not bounded to the original curve point",
            ));
        }
    }
    let mut cells = 0;
    for child in [low, high] {
        let world = curve_partition_agreement::certify(
            &original.curve,
            &child.curve,
            tolerance,
            remaining(cells)?,
        )
        .map_err(wrap)?;
        cells += world.visited;
        if !world.agreement_proven {
            return Err(refuse(
                "Stored child curve does not reproduce the original edge",
            ));
        }
    }
    let mut owner = vec![None; source.loops.len()];
    for use_ in &uses {
        owner[use_.wire] = Some(*use_);
    }
    for (wire, old_loop) in source.loops.iter().enumerate() {
        let new_loop = &candidate.loops[wire];
        let mut next = 0;
        for old in &old_loop.coedges {
            if old.edge != edge {
                if new_loop.coedges.get(next) != Some(old) {
                    return Err(refuse("Split candidate modified an unrelated coedge"));
                }
                next += 1;
                continue;
            }
            let (Some(use_), Some(first), Some(second)) = (
                owner[wire],
                new_loop.coedges.get(next),
                new_loop.coedges.get(next + 1),
            ) else {
                return Err(refuse("Split use lost one of its two children"));
            };
            let order = if old.reversed { [1, 0] } else { [0, 1] };
            if first.reversed != old.reversed
                || second.reversed != old.reversed
                || first.edge != children[order[0]]
                || second.edge != children[order[1]]
            {
                return Err(refuse("Split use children are misordered or misoriented"));
            }
            let end = first
                .pcurve
                .evaluate(first.pcurve.domain()[1])
                .map_err(wrap)?
                .point;
            let start = second
                .pcurve
                .evaluate(second.pcurve.domain()[0])
                .map_err(wrap)?
                .point;
            if end.len() != 2
                || start.len() != 2
                || end
                    .iter()
                    .zip(&start)
                    .any(|(a, b)| !((a - b).abs() <= PCURVE_JOIN_UV))
            {
                return Err(refuse("Split pcurve children do not rejoin in UV"));
            }
            let mut covered = 0.;
            for child in [first, second] {
                covered += reprove_use(source, candidate, use_, old, child, tolerance, &mut cells)?;
            }
            if let Some(trim) = old.trim() {
                let authored = (trim.curve_parameter[1] - trim.curve_parameter[0]).abs();
                let slack = TRIM_COVERAGE_RELATIVE * authored.max(hi - lo);
                if !((covered - authored).abs() <= slack) {
                    return Err(refuse(
                        "Child trim windows do not cover the authored window exactly once",
                    ));
                }
            }
            next += 2;
        }
        if next != new_loop.coedges.len() {
            return Err(refuse("Split candidate added an unrelated coedge"));
        }
    }
    candidate.validate().map_err(wrap)?;
    Ok(())
}

/// Split one edge at a strictly interior natural parameter and update every
/// face-local use atomically. Untrimmed nonperiodic uses are cut at the same
/// normalized clock as the 3D edge (mirrored for reversed uses). Authored trim
/// windows, periodic curves or pcurves and same-wire seam uses are split by
/// the shared-edge partition, which requires a closed two-use edge and
/// transfers trim windows and seam lifts from the original relation. Every
/// candidate is re-proved against the source; any failure returns no model.
pub fn split_edge(
    model: &Model,
    edge: usize,
    parameter: f64,
) -> Result<(Model, HealingStageReport)> {
    let Some(edge_model) = model.edges.get(edge) else {
        return Err(refuse("Split edge is out of range"));
    };
    if edge_model.degenerate {
        return Err(refuse("Degenerate edges are not split"));
    }
    let [lo, hi] = edge_model.curve.domain();
    if !parameter.is_finite() || parameter <= lo || parameter >= hi {
        return Err(refuse(
            "Split parameter must be finite and strictly interior",
        ));
    }
    let uses = edge_uses(model, edge)?;
    let seam = uses
        .iter()
        .enumerate()
        .any(|(index, a)| uses[..index].iter().any(|b| a.wire == b.wire));
    let authored = model
        .loops
        .iter()
        .flat_map(|wire| &wire.coedges)
        .filter(|coedge| coedge.edge == edge)
        .any(|coedge| coedge.trim().is_some() || coedge.pcurve.periodic);
    let (candidate, children, vertex) = if seam || authored || edge_model.curve.periodic {
        let split = shared::split(
            model,
            edge,
            &[parameter],
            "heal-edge-split",
            shared::Limits::default(),
        )
        .map_err(wrap)?;
        let (&[first, second], &[vertex]) = (split.edges(), split.vertices()) else {
            return Err(refuse(
                "Shared split did not return one vertex and two children",
            ));
        };
        (split.model().clone(), [first, second], vertex)
    } else {
        let fraction = (parameter - lo) / (hi - lo);
        let mut cuts = Vec::new();
        for (wire, loop_) in model.loops.iter().enumerate() {
            for (coedge, use_) in loop_.coedges.iter().enumerate() {
                if use_.edge != edge {
                    continue;
                }
                let [p0, p1] = use_.pcurve.domain();
                let t = if use_.reversed {
                    1. - fraction
                } else {
                    fraction
                };
                cuts.push(crate::edge_partition::PcurveCut {
                    wire,
                    coedge,
                    parameter: p0 + t * (p1 - p0),
                });
            }
        }
        let split =
            crate::edge_partition::partition(model, edge, parameter, &cuts, EDGE_SPLIT_MAX_CELLS)
                .map_err(wrap)?;
        (split.model, split.child_edges, split.vertex)
    };
    reprove(model, edge, parameter, &candidate, children, vertex)?;
    let mut stage = metric("edgeSplit");
    stage.fixed = 1;
    Ok((candidate, stage))
}

/// One caller-authorized split: a stable edge identity and a natural
/// parameter of that edge's stored 3D curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeSplitRequest {
    pub edge: TopoId,
    pub parameter: f64,
}

/// Apply every requested split through `split_edge`, each one re-proved
/// against the model staged so far. Requests on one edge are applied from the
/// highest parameter down, so the low child keeps the edge index and clock
/// for the remaining ones. A refused request leaves the staged model
/// untouched and stays visible as a typed skipped residual.
pub(super) fn split_stage(
    model: &Model,
    budget: EdgeFixBudget,
    requests: &[EdgeSplitRequest],
) -> Result<(Model, HealingStageReport)> {
    check_candidate_count(requests.len(), budget)?;
    let mut stage = metric("edgeSplit");
    let mut staged = model.clone();
    let mut edges: Vec<TopoId> = Vec::new();
    for request in requests {
        if !edges.contains(&request.edge) {
            edges.push(request.edge);
        }
    }
    for identity in edges {
        let mut parameters: Vec<f64> = requests
            .iter()
            .filter(|request| request.edge == identity)
            .map(|request| request.parameter)
            .collect();
        parameters.sort_by(|a, b| b.total_cmp(a));
        let edge = staged.1.edges.iter().position(|id| *id == identity);
        for parameter in parameters {
            let outcome = match edge {
                Some(edge) => split_edge(&staged, edge, parameter),
                None => Err(refuse("Requested split edge identity is not in the model")),
            };
            match outcome {
                Ok((next, _)) => {
                    staged = next;
                    stage.fixed += 1;
                }
                Err(error) => stage.skipped_details.push(HealingStageSkip {
                    entity: identity,
                    code: error.code.into(),
                    message: error.message,
                    measured_mm: None,
                }),
            }
        }
    }
    stage.skipped = stage.skipped_details.len();
    stage.remaining = stage.skipped;
    if stage.fixed + stage.skipped != requests.len() {
        return Err(fail(
            EDGE_FIX_INCOMPLETE,
            "A requested edge split was neither applied nor reported",
        ));
    }
    Ok((staged, stage))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split_cuboid() -> (Model, Model, f64) {
        let source = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let [lo, hi] = source.edges[0].curve.domain();
        let parameter = lo + 0.25 * (hi - lo);
        let (candidate, _) = split_edge(&source, 0, parameter).unwrap();
        (source, candidate, parameter)
    }

    fn check(source: &Model, candidate: &Model, parameter: f64) -> Result<()> {
        reprove(
            source,
            0,
            parameter,
            candidate,
            [0, source.edges.len()],
            source.vertices.len(),
        )
    }

    #[test]
    fn reproof_accepts_the_authored_split_and_refuses_every_tampered_candidate() {
        let (source, candidate, parameter) = split_cuboid();
        check(&source, &candidate, parameter).unwrap();
        let vertex = source.vertices.len();
        let child = source.edges.len();

        let mut moved = candidate.clone();
        moved.vertices[vertex].point[2] += 10. * source.tolerance_mm;
        let mut bent = candidate.clone();
        let last = bent.edges[0].curve.control_points.len() - 1;
        bent.edges[0].curve.control_points[last][1] += 1e-3;
        let mut unrelated = candidate.clone();
        unrelated.edges[1].curve.control_points[0][0] += 1e-9;
        let mut swapped = candidate.clone();
        for wire in &mut swapped.loops {
            for coedge in &mut wire.coedges {
                let edge = match coedge.edge {
                    0 => child,
                    edge if edge == child => 0,
                    edge => edge,
                };
                *coedge = Coedge::new(edge, coedge.reversed, coedge.pcurve.clone());
            }
        }
        let wire = candidate
            .loops
            .iter()
            .position(|wire| wire.coedges.iter().any(|coedge| coedge.edge == child))
            .unwrap();
        let slot = candidate.loops[wire]
            .coedges
            .iter()
            .position(|coedge| coedge.edge == child)
            .unwrap();
        let old = candidate.loops[wire].coedges[slot].clone();
        let mut drifted = candidate.clone();
        let mut pcurve = old.pcurve.clone();
        for point in &mut pcurve.control_points {
            point[0] += 1e-3;
            point[1] += 1e-3;
        }
        drifted.loops[wire].coedges[slot] = Coedge::new(old.edge, old.reversed, pcurve);
        let mut windowed = candidate.clone();
        windowed.loops[wire].coedges[slot] = old
            .clone()
            .with_trim(brep_topology::CoedgeTrim {
                curve_parameter: candidate.edges[old.edge].curve.domain(),
                pcurve_parameter: old.pcurve.domain(),
                periodic_lift: [[0; 2]; 2],
            })
            .unwrap();

        for (name, tampered) in [
            ("moved vertex", moved),
            ("bent child", bent),
            ("unrelated edge", unrelated),
            ("swapped children", swapped),
            ("drifted pcurve", drifted),
            ("invented window", windowed),
        ] {
            let error = check(&source, &tampered, parameter).expect_err(name);
            assert_eq!(error.code, EDGE_SPLIT_REFUSED, "{name}: {error:?}");
        }
        // The clock itself is part of the proof.
        assert_eq!(
            check(&source, &candidate, parameter + 1e-3)
                .unwrap_err()
                .code,
            EDGE_SPLIT_REFUSED
        );
    }
}
