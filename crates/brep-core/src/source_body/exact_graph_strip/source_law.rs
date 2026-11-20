//! Independent source-input inverse-radius law for immutable admitted volumes.
use super::*;
use nurbs_core::original_graph_transition::{
    CurvatureLawDecision, SourceContactCurvatureLaw, SourceCurvatureLawCoverage, SourceCurvatureLawReport,
};
use std::collections::BTreeSet;
pub struct TransitionSourceLawAudit<T = SourceCurvatureLawReport> {
    reports: Vec<(usize, T)>,
}
impl<T> TransitionSourceLawAudit<T> {
    pub fn reports(&self) -> &[(usize, T)] {
        &self.reports
    }
}
impl TransitionSourceLawAudit {
    pub fn all_within(&self) -> bool {
        !self.reports.is_empty()
            && self
                .reports
                .iter()
                .all(|(_, r)| r.decision == CurvatureLawDecision::Within)
    }
}
impl TransitionSourceLawAudit<SourceCurvatureLawCoverage> {
    pub fn all_within(&self) -> bool {
        !self.reports.is_empty()
            && self.reports.iter().all(|(_, r)| r.decision() == CurvatureLawDecision::Within)
    }
}
impl TransitionSourceLawAudit<[SourceCurvatureLawReport; 2]> {
    pub fn all_within(&self) -> bool {
        !self.reports.is_empty()
            && self.reports.iter().all(|(_, rails)| {
                rails.iter().all(|r| r.decision == CurvatureLawDecision::Within)
            })
    }
}
impl NativeVolume {
    /// Every transition must have exactly one matching reference. Geometry
    /// evidence is reused from this immutable admitted owner, not reissued
    /// against a rounded or differently revised model.
    pub fn inspect_transition_source_laws(
        &self,
        laws: &[(usize, SourceContactCurvatureLaw)],
        curvature_tolerance_inverse_mm: f64,
        radial_distance_tolerance_mm: f64,
        normal_chord_tolerance: f64,
        domain: [[f64; 2]; 2],
        b: &mut Budget,
    ) -> Result<TransitionSourceLawAudit> {
        self.validate_transition_source_laws(laws)?;
        let mut reports = Vec::new();
        for (face, law) in laws {
            let FaceGeometry::Transition(patch) = &self.topology().faces[*face].surface else {
                unreachable!()
            };
            reports.push((
                *face,
                patch.inspect_source_curvature_law(
                    law, curvature_tolerance_inverse_mm, radial_distance_tolerance_mm,
                    normal_chord_tolerance, domain, b,
                )?,
            ));
        }
        Ok(TransitionSourceLawAudit { reports })
    }

    /// Partition every saved transition over its complete normalized domain.
    /// Each face receives a share of the remaining work so a single difficult
    /// face cannot exhaust the budget. Unresolved leaves remain in the report.
    pub fn inspect_complete_transition_source_laws(
        &self,
        laws: &[(usize, SourceContactCurvatureLaw)],
        curvature_tolerance_inverse_mm: f64,
        radial_distance_tolerance_mm: f64,
        normal_chord_tolerance: f64,
        max_cells_per_face: usize,
        b: &mut Budget,
    ) -> Result<TransitionSourceLawAudit<SourceCurvatureLawCoverage>> {
        self.validate_transition_source_laws(laws)?;
        let mut reports = Vec::new();
        for (index, (face, law)) in laws.iter().enumerate() {
            let FaceGeometry::Transition(patch) = &self.topology().faces[*face].surface else {
                unreachable!()
            };
            let report = b.with_work_share(laws.len() - index, |share| {
                patch.inspect_complete_source_curvature_law(
                    law, curvature_tolerance_inverse_mm, radial_distance_tolerance_mm,
                    normal_chord_tolerance, max_cells_per_face, share,
                )
            })?;
            reports.push((*face, report));
        }
        Ok(TransitionSourceLawAudit { reports })
    }

    /// Check both complete source-side seams of each saved transition. A
    /// violation here identifies a constraint on the source contact itself.
    pub fn inspect_transition_source_law_seams(
        &self,
        laws: &[(usize, SourceContactCurvatureLaw)],
        curvature_tolerance_inverse_mm: f64,
        radial_distance_tolerance_mm: f64,
        normal_chord_tolerance: f64,
        b: &mut Budget,
    ) -> Result<TransitionSourceLawAudit<[SourceCurvatureLawReport; 2]>> {
        self.validate_transition_source_laws(laws)?;
        let mut reports = Vec::new();
        for (index, (face, law)) in laws.iter().enumerate() {
            let FaceGeometry::Transition(patch) = &self.topology().faces[*face].surface else {
                unreachable!()
            };
            let seams = b.with_work_share(laws.len() - index, |share| {
                patch.inspect_source_curvature_seams(
                    law, curvature_tolerance_inverse_mm, radial_distance_tolerance_mm,
                    normal_chord_tolerance, share,
                )
            })?;
            reports.push((*face, seams));
        }
        Ok(TransitionSourceLawAudit { reports })
    }

    fn validate_transition_source_laws(
        &self, laws: &[(usize, SourceContactCurvatureLaw)],
    ) -> Result<()> {
        let expected = self
            .topology()
            .faces
            .iter()
            .enumerate()
            .filter_map(|(i, f)| matches!(f.surface, FaceGeometry::Transition(_)).then_some(i))
            .collect::<BTreeSet<_>>();
        let provided = laws.iter().map(|(i, _)| *i).collect::<BTreeSet<_>>();
        require(
            expected == provided && provided.len() == laws.len(),
            "Source curvature laws must cover every transition exactly once",
        )?;
        for (face, law) in laws {
            let FaceGeometry::Transition(p) = &self.topology().faces[*face].surface else {
                unreachable!()
            };
            require(
                law.matches(p),
                "Source curvature law is stale or belongs to another transition",
            )?;
        }
        Ok(())
    }
}
