//! Materialize isolated pole crossings after file identity verification.
//! Never guess a pole from a near-zero normal or a sampled UV distance.
use super::{TrimRepair, refuse};
use crate::step_interchange::StepIdentityReport;
use brep_core::{
    Model, TopoId, TopoKind,
    healing::split_edge,
    pcurve_repair::{PoleCrossing, split_at_degenerate_pole},
};
use nurbs_core::{
    Result,
    curve::Curve,
    curve_plane,
    curve_surface_agreement::{self as lift, Status},
    surface::Surface,
};
use std::collections::BTreeSet;

const MAX_SPLITS: usize = 64;
const MAX_WORK: usize = 4_000_000;
const AGREEMENT_CELLS: usize = 100_000;
type EntityMap = [(TopoKind, usize, usize)];

fn spend(work: &mut usize, n: usize) -> Result<()> {
    *work = work
        .checked_sub(n)
        .ok_or_else(|| refuse("Pole repair exhausted the import work budget"))?;
    Ok(())
}

#[derive(Clone, Copy)]
pub(crate) struct Pole {
    pub(crate) axis: usize,
    pub(crate) parameter: f64,
    pub(crate) world: [f64; 3],
}

/// A clamped endpoint and one constant control row imply an identically
/// collapsed boundary, independently of the positive rational weights.
pub(crate) fn poles(s: &Surface) -> Vec<Pole> {
    let mut result = Vec::new();
    let nu = s.control_points.len();
    let nv = s.control_points[0].len();
    for (axis, knots, degree, n) in [
        (0, &s.knots_u, s.degree_u, nu),
        (1, &s.knots_v, s.degree_v, nv),
    ] {
        for high in [false, true] {
            let t = knots[if high { n } else { degree }];
            if (if high { knots[n + degree] } else { knots[0] }) != t {
                continue;
            }
            let row = if high { n - 1 } else { 0 };
            let at = |k: usize| {
                if axis == 0 {
                    &s.control_points[row][k]
                } else {
                    &s.control_points[k][row]
                }
            };
            if (1..if axis == 0 { nv } else { nu }).all(|i| at(i) == at(0)) {
                let p = at(0);
                result.push(Pole {
                    axis,
                    parameter: t,
                    world: [p[0], p[1], p[2]],
                });
            }
        }
    }
    result
}

/// On a one-sided control hull the positive basis excludes interior span
/// contacts. At an internal knot only bases with open support count. For a
/// straddling hull require an isolated, exactly representable original root.
fn parameter(c: &Curve, pole: Pole, work: &mut usize) -> Result<Option<f64>> {
    let k = pole.axis;
    let t = pole.parameter;
    let [lo, hi] = c.domain();
    spend(work, c.knots.len())?;
    let below = c.control_points.iter().any(|p| p[k] < t);
    let above = c.control_points.iter().any(|p| p[k] > t);
    if !below || !above {
        if !below && !above {
            return Ok(None);
        }
        if !c.control_points.iter().any(|p| p[k] == t) {
            return Ok(None);
        }
        for span in c.degree..c.control_points.len() {
            let u = c.knots[span];
            if u == c.knots[span + 1] {
                continue;
            }
            spend(work, c.degree + 1)?;
            if (span - c.degree..=span).all(|i| c.control_points[i][k] == t) {
                return Err(refuse(
                    "A regular edge contains a non-isolated pole interval",
                ));
            }
            if u <= lo || u >= hi {
                continue;
            }
            let active = (span - c.degree..span).filter(|&i| c.knots[i] < u);
            if active.clone().next().is_some()
                && active.into_iter().all(|i| c.control_points[i][k] == t)
            {
                return Ok(Some(u));
            }
        }
        return Ok(None);
    }
    let mut spatial = c.clone();
    for p in &mut spatial.control_points {
        p.push(0.);
    }
    let mut n = [0.; 3];
    n[k] = 1.;
    let cap = (*work).min(16384);
    if cap == 0 {
        return Err(refuse("No work remains for pole isolation"));
    }
    let proof = curve_plane::inspect_with_exact_budget(
        &spatial,
        n,
        t,
        1e-12,
        cap,
        (*work).min(100_000) as u64,
    )?;
    spend(
        work,
        proof
            .work
            .saturating_add(proof.exact_predicate_work as usize),
    )?;
    if !proof.coverage_resolved || !proof.all_roots_isolated {
        return Err(refuse("Pole contacts could not be fully isolated"));
    }
    for event in proof.root_events() {
        let [a, b] = event.parameter_bounds;
        if a != b {
            return Err(refuse(
                "Pole contact requires a nonrepresentable split parameter",
            ));
        }
        if a > lo && a < hi {
            return Ok(Some(a));
        }
    }
    Ok(None)
}

struct Crossing {
    face: usize,
    edge: usize,
    reversed: bool,
    world: [f64; 3],
    parameter: f64,
    branches: PoleCrossing,
}
fn find(model: &Model, work: &mut usize) -> Result<Option<Crossing>> {
    for (face, f) in model.faces.iter().enumerate() {
        let s = &f.surface;
        spend(
            work,
            s.control_points
                .len()
                .saturating_add(s.control_points[0].len()),
        )?;
        let candidates = poles(s);
        if candidates.is_empty() {
            continue;
        }
        for &wire in std::iter::once(&f.outer).chain(&f.holes) {
            for coedge in &model.loops[wire].coedges {
                let edge = coedge.edge;
                let spatial = &model.edges[edge];
                if spatial.degenerate {
                    continue;
                }
                let c = &coedge.pcurve;
                for &pole in &candidates {
                    let Some(t) = parameter(c, pole, work)? else {
                        continue;
                    };
                    if coedge.trim().is_some() {
                        return Err(refuse(
                            "A pole crossing on a restricted edge needs a separate trim partition",
                        ));
                    }
                    let uv = c.evaluate(t)?.point;
                    let mut at = [uv[0], uv[1]];
                    at[pole.axis] = pole.parameter;
                    let branches = split_at_degenerate_pole(c, s, at, t, 1e-10)?;
                    let [u, v] = c.domain();
                    let [a, b] = spatial.curve.domain();
                    let fraction = if coedge.reversed {
                        (v - t) / (v - u)
                    } else {
                        (t - u) / (v - u)
                    };
                    let parameter = (b - a).mul_add(fraction, a);
                    if !(a < parameter && parameter < b) {
                        return Err(refuse("Pole split collapsed on the spatial edge clock"));
                    }
                    return Ok(Some(Crossing {
                        face,
                        edge,
                        reversed: coedge.reversed,
                        world: pole.world,
                        parameter,
                        branches,
                    }));
                }
            }
        }
    }
    Ok(None)
}

fn split(source: &Model, event: &Crossing, work: &mut usize) -> Result<(Model, usize)> {
    let (candidate, _) = split_edge(source, event.edge, event.parameter)?;
    let at = candidate.vertices[source.vertices.len()].point;
    let gap = at.iter().zip(event.world).fold(0_f64, |sum, (&a, b)| {
        (sum + (a - b).abs().next_up()).next_up()
    });
    if !gap.is_finite() || gap > source.tolerance_mm {
        return Err(refuse("New spatial vertex is outside the certified pole"));
    }
    let surface = &source.faces[event.face].surface;
    let mut children = [event.edge, source.edges.len()];
    if event.reversed {
        children.reverse();
    }
    let mut cells = 0;
    for (i, branch) in children
        .into_iter()
        .zip([&event.branches.incoming, &event.branches.outgoing])
    {
        let room = (*work).min(AGREEMENT_CELLS - cells);
        if room == 0 {
            return Err(refuse("Pole split exhausted its boundary agreement budget"));
        }
        let proof = lift::verify(
            &candidate.edges[i].curve,
            &branch.curve,
            surface,
            event.reversed,
            source.tolerance_mm,
            room,
        )?;
        spend(work, proof.cells)?;
        if proof.status != Status::WithinTolerance {
            return Err(refuse(
                "Pole branch does not agree with its retained spatial edge",
            ));
        }
        cells += proof.cells;
    }
    Ok((candidate, cells))
}

fn ids(m: &Model) -> BTreeSet<TopoId> {
    let t = &m.1;
    t.vertices
        .iter()
        .chain(&t.edges)
        .chain(&t.loops)
        .chain(&t.faces)
        .chain(&t.shells)
        .chain(&t.bodies)
        .copied()
        .collect()
}

/// The importer owns this staging model. A failure discards it together with
/// its history, and no partial repair list reaches the caller.
pub(crate) fn repair(
    model: &mut Model,
    map: &EntityMap,
    identity: &mut StepIdentityReport,
    repairs: &mut Vec<TrimRepair>,
) -> Result<()> {
    let mut work = MAX_WORK;
    let Some(mut event) = find(model, &mut work)? else {
        return Ok(());
    };
    let before = ids(model);
    let mut edge_ids = vec![None; model.edges.len()];
    let mut face_ids = vec![None; model.faces.len()];
    for &(kind, index, id) in map {
        let entries = match kind {
            TopoKind::Face => &mut face_ids,
            TopoKind::Edge => &mut edge_ids,
            _ => continue,
        };
        if let Some(slot) = entries.get_mut(index) {
            *slot = Some(id);
        }
    }
    for _ in 0..MAX_SPLITS {
        let entity =
            face_ids[event.face].ok_or_else(|| refuse("Missing source face for pole repair"))?;
        let curve = edge_ids[event.edge];
        spend(
            &mut work,
            model.edges.len().saturating_add(model.loops.len()),
        )?;
        let (candidate, agreement_cells) = split(model, &event, &mut work)?;
        edge_ids.push(curve);
        *model = candidate;
        repairs.push(TrimRepair {
            entity,
            curve,
            action: "splitDegeneratePole",
            chart_origin: None,
            agreement_cells,
        });
        let Some(next) = find(model, &mut work)? else {
            let after = ids(model);
            if identity.preserved {
                identity.preserved_count = before.intersection(&after).count();
                identity.lost_count = before.len() - identity.preserved_count;
                identity.created_count = after.len() - identity.preserved_count;
                identity.preserved = false;
            } else {
                identity.created_count = after.len();
            }
            return Ok(());
        };
        event = next;
    }
    Err(refuse("Pole split count exceeds the import limit"))
}
