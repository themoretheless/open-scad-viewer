use super::{
    CircularRimCurvatureAudit, CircularRimSeamAudit, CircularRimWallAudit, RootedCircularRim,
};
use crate::Result;

pub struct CircularRimApplicationAudit {
    pub wall: CircularRimWallAudit,
    pub curvature: Option<CircularRimCurvatureAudit>,
    pub seams: Option<CircularRimSeamAudit>,
}

impl CircularRimApplicationAudit {
    pub fn proven(&self) -> bool {
        self.wall.inspected_pairs == self.wall.total_pairs
            && self.wall.interval_mm.is_some_and(|[lower, _]| lower > 0.)
            && self
                .curvature
                .as_ref()
                .is_some_and(|audit| audit.upper_per_mm.is_some())
            && self.seams.as_ref().is_some_and(|audit| {
                audit.seam_count > 0
                    && audit.within_tolerance == audit.seam_count
                    && audit.unresolved_edges.is_empty()
            })
    }
}

impl RootedCircularRim {
    /// Run the geometry checks required before the resumable seam check.
    pub fn audit_application_geometry(
        &self,
        orientation_ray: [[f64; 3]; 2],
        chord_ray: [[f64; 3]; 2],
        refine_to_mm: Option<f64>,
    ) -> Result<CircularRimApplicationAudit> {
        let wall = self.audit_wall(orientation_ray, chord_ray, 1e-6, refine_to_mm)?;
        let curvature = if wall.inspected_pairs == wall.total_pairs
            && wall.interval_mm.is_some_and(|[lower, _]| lower > 0.)
        {
            Some(self.audit_curvature()?)
        } else {
            None
        };
        Ok(CircularRimApplicationAudit {
            wall,
            curvature,
            seams: None,
        })
    }

    /// Recompute all evidence on one authored candidate. The wall witness is
    /// admitted by the material volume audit before it can bound thickness.
    pub fn audit_application(
        &self,
        orientation_ray: [[f64; 3]; 2],
        chord_ray: [[f64; 3]; 2],
        refine_to_mm: Option<f64>,
        seam_ranges: usize,
        seam_cells_per_range: usize,
    ) -> Result<CircularRimApplicationAudit> {
        let mut audit = self.audit_application_geometry(orientation_ray, chord_ray, refine_to_mm)?;
        if audit.curvature
            .as_ref()
            .is_some_and(|audit| audit.upper_per_mm.is_some())
        {
            audit.seams = Some(self.audit_seams(seam_ranges, seam_cells_per_range)?);
        }
        Ok(audit)
    }
}
