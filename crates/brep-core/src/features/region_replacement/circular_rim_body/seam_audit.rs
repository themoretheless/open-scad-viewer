use super::{RootedCircularRim, refused};
use crate::{Coedge, Face, Result, face_curvature};
use cad_predicates::BezierIdentity;
use nurbs_core::surface_g2_pcurves::{
    FieldDecision, G2PcurveTolerance, PcurveSeam, inspect_span_fields_on_range,
};
use std::collections::BTreeSet;

/// A complete list of seams incident to the transition, with work-bounded
/// failures left visible.
pub struct CircularRimSeamAudit {
    pub seam_count: usize,
    pub within_tolerance: usize,
    pub flat_seams: usize,
    pub unresolved_edges: Vec<usize>,
}

/// Resumable G2 verification. Each advance consumes at most one interval
/// or one planar seam and keeps one coherent normal orientation per edge.
pub struct CircularRimSeamCheck<'a> {
    model: &'a crate::Model,
    edges: Vec<usize>,
    uses: Vec<Vec<(usize, &'a Coedge)>>,
    regular: Vec<Option<bool>>,
    ranges: usize,
    cells_per_range: usize,
    cursor: usize,
    range: usize,
    viable: [bool; 2],
    report: CircularRimSeamAudit,
}

impl RootedCircularRim {
    pub fn begin_seam_check(
        &self,
        ranges: usize,
        cells_per_range: usize,
    ) -> Result<CircularRimSeamCheck<'_>> {
        if !(1..=16).contains(&ranges) || !(1..=100_000).contains(&cells_per_range) {
            return Err(refused("Circular rim G2 audit needs bounded interval work"));
        }
        let model = &self.model;
        if self.transition_faces.is_empty() || self.transition_faces.end != model.faces.len() {
            return Err(refused(
                "Circular rim transition scope differs from its assembled body",
            ));
        }
        let agreement = crate::boundary_agreement::verify_exact_active_edges(model, 1_000_000)?;
        let edges: BTreeSet<_> = self
            .transition_faces
            .clone()
            .flat_map(|face| {
                let face = &model.faces[face];
                std::iter::once(face.outer)
                    .chain(face.holes.iter().copied())
                    .flat_map(|wire| &model.loops[wire].coedges)
                    .map(|c| c.edge)
            })
            .collect();
        let mut uses = vec![Vec::new(); model.edges.len()];
        for entry in &agreement.uses {
            if entry
                .decision
                .as_ref()
                .is_some_and(|proof| proof.outcome == BezierIdentity::Equal)
            {
                uses[entry.edge].push((entry.face, &model.loops[entry.wire].coedges[entry.coedge]));
            }
        }
        Ok(CircularRimSeamCheck {
            model,
            report: CircularRimSeamAudit {
                seam_count: edges.len(),
                within_tolerance: 0,
                flat_seams: 0,
                unresolved_edges: Vec::new(),
            },
            edges: edges.into_iter().collect(),
            uses,
            regular: vec![None; model.faces.len()],
            ranges,
            cells_per_range,
            cursor: 0,
            range: 0,
            viable: [true; 2],
        })
    }

    pub fn audit_seams(
        &self,
        ranges: usize,
        cells_per_range: usize,
    ) -> Result<CircularRimSeamAudit> {
        let mut check = self.begin_seam_check(ranges, cells_per_range)?;
        while !check.done() {
            check.advance()?;
        }
        check.finish()
    }
}

impl CircularRimSeamCheck<'_> {
    pub fn done(&self) -> bool {
        self.cursor == self.edges.len()
    }

    pub fn resume_at(&self) -> Option<(usize, usize)> {
        self.edges.get(self.cursor).map(|&edge| (edge, self.range))
    }

    pub fn completed_seams(&self) -> usize {
        self.cursor
    }

    pub fn total_seams(&self) -> usize {
        self.edges.len()
    }

    pub fn finish(self) -> Result<CircularRimSeamAudit> {
        if !self.done() {
            return Err(refused("Circular rim seam check is incomplete"));
        }
        Ok(self.report)
    }

    fn complete(&mut self, proven: bool, flat: bool) {
        if proven {
            self.report.within_tolerance += 1;
            if flat {
                self.report.flat_seams += 1;
            }
        } else {
            self.report.unresolved_edges.push(self.edges[self.cursor]);
        }
        self.cursor += 1;
        self.range = 0;
        self.viable = [true; 2];
    }

    pub fn advance(&mut self) -> Result<()> {
        let Some(&edge) = self.edges.get(self.cursor) else {
            return Ok(());
        };
        let model = self.model;
        let &[(a, ca), (b, cb)] = self.uses[edge].as_slice() else {
            self.complete(false, false);
            return Ok(());
        };
        if a == b || model.edges[edge].degenerate {
            self.complete(false, false);
            return Ok(());
        }
        let surfaces = [&model.faces[a].surface, &model.faces[b].surface];
        if self.range == 0 {
            let flat = flat_contact(&model.faces[a], ca, &model.faces[b])
                || flat_contact(&model.faces[b], cb, &model.faces[a]);
            if flat {
                for face in [a, b] {
                    if self.regular[face].is_none() {
                        let r = face_curvature::inspect_natural_support(
                            &model.faces[face].surface,
                            10.,
                            model.tolerance_mm,
                            1e-8,
                            face_curvature::Limits {
                                cells: 50_000,
                                domain_cells: 1_000_000,
                                shape_cells: 1_000_000,
                            },
                        )?;
                        self.regular[face] = Some(r.decision == face_curvature::Decision::Within);
                    }
                }
                self.complete([a, b].iter().all(|&i| self.regular[i] == Some(true)), true);
                return Ok(());
            }
            if ca.trim().is_some()
                || cb.trim().is_some()
                || !surfaces.iter().all(|s| {
                    !s.periodic_u
                        && !s.periodic_v
                        && s.control_points.len() == s.degree_u + 1
                        && s.control_points[0].len() == s.degree_v + 1
                })
            {
                self.complete(false, false);
                return Ok(());
            }
        }
        let seam = PcurveSeam {
            curve: &model.edges[edge].curve,
            pcurves: [&ca.pcurve, &cb.pcurve],
            surfaces,
            reversed: [ca.reversed, cb.reversed],
        };
        let tolerance = G2PcurveTolerance {
            position: model.tolerance_mm,
            normal: 1e-7,
            curvature: 1e-6,
        };
        let range = [self.range, self.range + 1].map(|j| j as f64 / self.ranges as f64);
        let report =
            inspect_span_fields_on_range(seam, tolerance, range, self.cells_per_range, 100_000)?;
        for (viable, bounds) in self.viable.iter_mut().zip(&report.branches) {
            *viable &= report.decision == FieldDecision::Enclosed
                && report.one_sided_regular
                && bounds.normal_upper.is_some_and(|n| n <= tolerance.normal)
                && bounds
                    .tensor_upper
                    .is_some_and(|k| k <= tolerance.curvature);
        }
        self.range += 1;
        let proven = self.viable.into_iter().any(|ok| ok);
        if !proven || self.range == self.ranges {
            self.complete(proven, false);
        }
        Ok(())
    }
}

// All derivatives up to second order of the height vanish along this
// clamped row. Exact coedge lifts and a separate regularity proof are still
// required before this gives G2 with the horizontal planar support.
fn flat_contact(transition: &Face, coedge: &Coedge, plane: &Face) -> bool {
    let s = &transition.surface;
    let v = s.knots_v[s.degree_v];
    s.degree_v >= 2
        && !s.periodic_v
        && s.knots_v[..=s.degree_v].iter().all(|&k| k == v)
        && coedge.pcurve.control_points.iter().all(|p| p[1] == v)
        && s.control_points
            .iter()
            .all(|row| row[..3].iter().all(|p| p[2] == 0.))
        && plane
            .surface
            .control_points
            .iter()
            .flatten()
            .all(|p| p[2] == 0.)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Surface;

    #[test]
    fn plane_contact_requires_zero_second_height_jet_on_the_owned_row() {
        let mut transition = Face {
            surface: Surface {
                degree_u: 1,
                degree_v: 3,
                knots_u: vec![0., 0., 1., 1.],
                knots_v: vec![0., 0., 0., 0., 1., 1., 1., 1.],
                control_points: [0., 1.]
                    .into_iter()
                    .map(|x| {
                        vec![
                            vec![x, 0., 0.],
                            vec![x, 1., 0.],
                            vec![x, 2., 0.],
                            vec![x, 3., 1.],
                        ]
                    })
                    .collect(),
                weights: vec![vec![1.; 4]; 2],
                periodic_u: false,
                periodic_v: false,
            },
            outer: 0,
            holes: Vec::new(),
        };
        let mut plane = transition.clone();
        for p in plane.surface.control_points.iter_mut().flatten() {
            p[2] = 0.;
        }
        let contact = Coedge::new(0, false, crate::line(vec![0., 0.], vec![1., 0.]));
        let outside = Coedge::new(0, false, crate::line(vec![0., 1.], vec![1., 1.]));
        assert!(flat_contact(&transition, &contact, &plane));
        assert!(!flat_contact(&transition, &outside, &plane));
        transition.surface.control_points[1][2][2] = 0.01;
        assert!(!flat_contact(&transition, &contact, &plane));
    }
}
