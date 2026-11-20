use super::*;
use nurbs_core::{surface::Surface, trim_region_audit};
#[derive(Default)]
pub(super) struct Work {
    pub cells: usize,
    pub pairs: usize,
}
pub(super) fn audit(
    loops: &[Vec<Curve>],
    uv: f64,
    w: &mut Work,
    l: ClosedCutLimits,
) -> Result<Option<bool>> {
    if l.cells - w.cells < 2 || w.pairs == l.pairs {
        return Err(unproven("Shared closed-cut trim budget exhausted"));
    }
    let r = trim_region_audit::inspect_shared(loops, uv, l.pairs - w.pairs, l.cells - w.cells)?;
    w.cells += r.cells + r.domain_cells;
    w.pairs += r.pairs;
    if r.valid.is_none() {
        return Err(unproven(&format!(
            "Closed-cut trim proof unresolved: {} {:?}",
            r.reason, r.problem_loops
        )));
    }
    Ok(if r.valid == Some(true) && r.winding[0] != Some(1) {
        Some(false)
    } else {
        r.valid
    })
}
pub(super) fn lift(
    c: &Curve,
    pc: &Curve,
    s: &Surface,
    reverse: bool,
    tol: f64,
    w: &mut Work,
    l: ClosedCutLimits,
) -> Result<()> {
    if w.cells == l.cells {
        return Err(unproven("Shared closed-cut lift budget exhausted"));
    }
    let r =
        curve_surface_agreement::verify(c, pc, s, reverse, tol, (l.cells - w.cells).min(100000))?;
    // A coefficient-only proof still requires one admission cell on replay.
    w.cells += r.cells.max(1);
    if r.status != Status::WithinTolerance {
        return Err(unproven(
            "Actual closed-cut boundary lift is unresolved or mismatched",
        ));
    }
    Ok(())
}

pub(super) fn lift_owned_face(
    source: &Model,
    face_id: usize,
    work: &mut Work,
    limits: ClosedCutLimits,
) -> Result<()> {
    let face = &source.faces[face_id];
    for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
        for (slot, c) in source.loops[wire].coedges.iter().enumerate() {
            let e = &source.edges[c.edge];
            let tol = source.tolerance_mm.min(
                *source
                    .1
                    .local_tolerances_mm
                    .get(&source.1.edges[c.edge])
                    .unwrap_or(&source.tolerance_mm),
            );
            if let Some(mut range) = c.edge_interval() {
                if c.reversed {
                    range.reverse();
                }
                let exact_budget = ((limits.cells - work.cells) / 2).min(100_000);
                if exact_budget > 0 {
                    let proof = curve_surface_agreement::verify_exact_trimmed(
                        &e.curve, &c.pcurve, &face.surface, false, range,
                        c.trim().unwrap().pcurve_parameter, exact_budget as u64,
                    )?;
                    if let Some(proof) = proof {
                        work.cells += proof.work_used as usize;
                        if proof.outcome == cad_predicates::BezierIdentity::Equal {
                            continue;
                        }
                    }
                }
                let remaining = (limits.cells - work.cells).min(100_000);
                if remaining == 0 {
                    return Err(unproven("Closed cut exhausted active edge agreement cells"));
                }
                let (status, cells) = crate::boundary_agreement::verify_authored_use_at_tolerance(
                    source, face_id, wire, slot, tol, remaining,
                )?;
                work.cells += cells;
                if status != Status::WithinTolerance {
                    return Err(unproven("Closed cut active edge/lift remains unproven"));
                }
                continue;
            }
            if c.trim().is_some_and(|t| {
                t.curve_parameter != e.curve.domain()
                    || t.pcurve_parameter != c.pcurve.domain()
                    || t.periodic_lift != [[0; 2]; 2]
            }) {
                return Err(unproven("Closed cut needs complete original coedge windows"));
            }
            lift(
                &e.curve,
                &c.pcurve,
                &face.surface,
                c.reversed,
                tol,
                work,
                limits,
            )?;
        }
    }
    Ok(())
}
