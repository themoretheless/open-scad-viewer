//! Whole-contour and edge-use checks for a sewn rim awaiting application.
use super::refused;
use crate::{Model, face_domain, watertight};
use nurbs_core::{Result, curve_surface_agreement};

pub struct RimBoundaryAudit {
    pub faces: usize,
    pub edge_uses: usize,
    pub trace_cells: usize,
}

/// Checks trimmed UV material and the complete spatial lift of every edge use.
/// Interference between faces and global outward orientation are separate checks.
pub fn audit_planar_rim_boundary(model: &Model) -> Result<RimBoundaryAudit> {
    model.validate()?;
    if model.bodies.len() != 1 || model.shells.len() != 1 || !model.shells[0].closed {
        return Err(refused("Expected one closed rim shell"));
    }
    let incidence = watertight::inspect_shell_closures(model);
    if incidence
        .iter()
        .any(|s| !s.boundary_edges.is_empty() || !s.incompatible_edges.is_empty())
    {
        return Err(refused(
            "The rim shell has an open or inconsistently directed edge",
        ));
    }
    let trims = face_domain::audit_trim_regions(model, 1e-8, 10_000, 100_000, 1_000_000)?;
    if !trims.all_valid {
        return Err(refused("Rim trimming contours could not be verified"));
    }
    let mut cells = 0usize;
    let mut uses = 0;
    for (index, face) in model.faces.iter().enumerate() {
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            for (slot, co) in model.loops[wire].coedges.iter().enumerate() {
                let curve = &model.edges[co.edge].curve;
                let bound = co.trim().is_none()
                    && crate::self_intersection::projected_strip::rail_bounds::boundary_upper(
                        curve,
                        &co.pcurve,
                        &face.surface,
                        co.reversed,
                    )
                    .is_some_and(|upper| upper <= model.tolerance_mm);
                if !bound {
                    let budget = 100_000usize.saturating_sub(cells).min(4096);
                    let (status, spent) = if co.trim().is_some() {
                        crate::boundary_agreement::verify_authored_use_at_tolerance(
                            model,
                            index,
                            wire,
                            slot,
                            model.tolerance_mm,
                            budget,
                        )?
                    } else {
                        let proof = curve_surface_agreement::verify(
                            curve,
                            &co.pcurve,
                            &face.surface,
                            co.reversed,
                            model.tolerance_mm,
                            budget,
                        )?;
                        (proof.status, proof.cells)
                    };
                    if status != curve_surface_agreement::Status::WithinTolerance {
                        return Err(refused(
                            "A rim edge does not have a verified trace on its incident face",
                        ));
                    }
                    cells += spent;
                }
                uses += 1;
            }
        }
    }
    Ok(RimBoundaryAudit {
        faces: model.faces.len(),
        edge_uses: uses,
        trace_cells: cells,
    })
}
