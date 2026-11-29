use super::*;

/// Match a sheet boundary's endpoints to an immutable source curve, changing
/// incident endpoint controls only. Rechecks every resulting boundary use.
pub fn align_patch_endpoints(
    target: &Model,
    target_coedge: usize,
    source_curve: &nurbs_core::curve::Curve,
    max_change: f64,
    max_verification_cells: usize,
) -> Result<EndpointAlignment> {
    align_patch_endpoints_many(
        target,
        &[(target_coedge, source_curve)],
        max_change,
        max_verification_cells,
    )
}
/// Verification cells one endpoint alignment may spend.
pub(super) const MAX_ALIGNMENT_CELLS: usize = 100000;

fn invalid_alignment() -> Error {
    Error::new(
        "BREP_INVALID_THREAD_PATCH",
        "Endpoint alignment requires a clamped single-face sheet and finite movement budget",
    )
}

pub(super) fn clamped_spatial(c: &nurbs_core::curve::Curve) -> bool {
    let [a, b] = c.domain();
    c.control_points[0].len() == 3
        && c.knots[..=c.degree].iter().all(|&k| k == a)
        && c.knots[c.knots.len() - c.degree - 1..]
            .iter()
            .all(|&k| k == b)
}

/// Refuse anything but a clamped single-face open sheet whose edge ends sit
/// exactly on their vertices, with a finite movement and cell budget.
fn check_alignment_input(
    target: &Model,
    boundaries: &[(usize, &nurbs_core::curve::Curve)],
    max_change: f64,
    max_verification_cells: usize,
) -> Result<()> {
    target.validate()?;
    if boundaries.is_empty() || boundaries.len() > target.edges.len() {
        return Err(invalid_alignment());
    }
    for (_, curve) in boundaries {
        curve.validate()?;
    }
    if !max_change.is_finite()
        || max_change < 0.
        || max_verification_cells > MAX_ALIGNMENT_CELLS
        || target.faces.len() != 1
        || target.loops.len() != 1
        || target.shells.len() != 1
        || target.shells[0].closed
        || !target.bodies.is_empty()
    {
        return Err(invalid_alignment());
    }
    if boundaries.iter().any(|(_, c)| !clamped_spatial(c))
        || target.edges.iter().any(|e| !clamped_spatial(&e.curve))
    {
        return Err(invalid_alignment());
    }
    for e in &target.edges {
        let first = e
            .curve
            .control_points
            .first()
            .ok_or_else(invalid_alignment)?;
        let last = e
            .curve
            .control_points
            .last()
            .ok_or_else(invalid_alignment)?;
        if first.as_slice() != target.vertices[e.vertices[0]].point.as_slice()
            || last.as_slice() != target.vertices[e.vertices[1]].point.as_slice()
        {
            return Err(invalid_alignment());
        }
    }
    Ok(())
}

/// Desired position of every touched vertex; the source curve runs against
/// the forward target coedge. Conflicting assignments refuse.
fn collect_endpoint_assignments(
    target: &Model,
    boundaries: &[(usize, &nurbs_core::curve::Curve)],
) -> Result<std::collections::BTreeMap<usize, [f64; 3]>> {
    let mut assignments = std::collections::BTreeMap::new();
    for &(index, curve) in boundaries {
        let coedge = target.loops[0]
            .coedges
            .get(index)
            .ok_or_else(invalid_alignment)?;
        if coedge.reversed {
            return Err(invalid_alignment());
        }
        let edge = &target.edges[coedge.edge];
        let desired = [
            curve.control_points.last().ok_or_else(invalid_alignment)?,
            &curve.control_points[0],
        ];
        for i in 0..2 {
            let p = [desired[i][0], desired[i][1], desired[i][2]];
            if let Some(previous) = assignments.insert(edge.vertices[i], p)
                && previous != p
            {
                return Err(Error::new(
                    "BREP_INVALID_THREAD_PATCH",
                    "Conflicting endpoint assignments",
                ));
            }
        }
    }
    Ok(assignments)
}

/// Outward-rounded Euclidean distance between two points.
fn movement_upper_bound(original: [f64; 3], p: [f64; 3]) -> f64 {
    let mut squared: f64 = 0.;
    for axis in 0..3 {
        if original[axis] == p[axis] {
            continue;
        }
        let delta = (original[axis] - p[axis]).abs().next_up();
        squared = (squared + (delta * delta).next_up()).next_up();
    }
    if squared == 0. {
        0.
    } else {
        squared.sqrt().next_up()
    }
}

/// Refusal texts of one sheet edit's boundary recheck.
pub(super) struct BoundaryRecheckMessages {
    pub(super) exhausted: &'static str,
    pub(super) unproved: &'static str,
}

/// Recheck every boundary use of the edited sheet under one budget.
pub(super) fn verify_edited_boundaries(
    result: &Model,
    max_verification_cells: usize,
    messages: BoundaryRecheckMessages,
) -> Result<(Vec<Report>, usize)> {
    use nurbs_core::curve_surface_agreement::{self, Status};
    let mut used = 0;
    let mut agreements = Vec::new();
    for c in &result.loops[0].coedges {
        if used == max_verification_cells {
            return Err(Error::new(
                "BREP_THREAD_PATCH_UNRESOLVED",
                messages.exhausted,
            ));
        }
        let report = curve_surface_agreement::verify(
            &result.edges[c.edge].curve,
            &c.pcurve,
            &result.faces[0].surface,
            c.reversed,
            result.tolerance_mm,
            max_verification_cells - used,
        )?;
        used += report.cells;
        if report.status != Status::WithinTolerance {
            return Err(Error::new(
                "BREP_THREAD_PATCH_UNRESOLVED",
                messages.unproved,
            ));
        }
        agreements.push(report);
    }
    Ok((agreements, used))
}

/// Agree on all endpoint assignments before editing. Conflicting assignments
/// to the same vertex refuse, even when their difference is below tolerance.
pub fn align_patch_endpoints_many(
    target: &Model,
    boundaries: &[(usize, &nurbs_core::curve::Curve)],
    max_change: f64,
    max_verification_cells: usize,
) -> Result<EndpointAlignment> {
    check_alignment_input(target, boundaries, max_change, max_verification_cells)?;
    let assignments = collect_endpoint_assignments(target, boundaries)?;
    let mut result = target.clone();
    let mut bound: f64 = 0.;
    for (vertex, p) in assignments {
        bound = bound.max(movement_upper_bound(target.vertices[vertex].point, p));
        result.vertices[vertex].point = p;
    }
    if !bound.is_finite() || bound > max_change {
        return Err(Error::new(
            "BREP_THREAD_PATCH_UNRESOLVED",
            "Endpoint movement exceeds requested budget",
        ));
    }
    let vertices = &result.0.vertices;
    for e in &mut result.0.edges {
        e.curve.control_points[0] = vertices[e.vertices[0]].point.to_vec();
        if let Some(last) = e.curve.control_points.last_mut() {
            *last = vertices[e.vertices[1]].point.to_vec();
        }
    }
    let (agreements, used) = verify_edited_boundaries(
        &result,
        max_verification_cells,
        BoundaryRecheckMessages {
            exhausted: "Alignment verification budget exhausted",
            unproved: "Edited boundary agreement unproved",
        },
    )?;
    result.rebuild_topology_ids();
    result.inherit_topology_ids(&[target]);
    result.validate()?;
    Ok(EndpointAlignment {
        model: result,
        max_curve_change_upper_bound: bound,
        agreements,
        verification_cells: used,
    })
}
