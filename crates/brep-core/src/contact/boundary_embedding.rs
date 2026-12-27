//! Joint evidence for a closed embedded boundary. Material roles, nesting and
//! outward orientation are deliberately separate requirements for solid volume.
pub mod regularity;
mod retained_rectangles;
use crate::{
    Error, Model, Result, boundary_agreement, face_contacts, face_domain, self_intersection,
};
use nurbs_core::numerics::progress::Stage;
pub use retained_rectangles::{
    RectangleRestriction, RetainedRectangleReport, inspect_retained_rectangles,
};

/// What whoever watches the check is told.
const STAGE: &str = "boundary check";

#[derive(Clone, Copy)]
pub struct Limits {
    pub exact_work: u64,
    pub trim_pairs: usize,
    pub trim_cells: usize,
    pub trim_domain_cells: usize,
    pub spans: usize,
    pub contacts: face_contacts::Limits,
}
pub struct Report {
    pub proven: bool,
    pub hull_contacts: Vec<crate::boundary_hull_contact::Certificate>,
    pub agreement: boundary_agreement::ExactReport,
    pub trim: face_domain::TrimAudit,
    pub intersections: self_intersection::Report,
    pub cap_contacts: Vec<(usize, crate::sweep_cap_contacts::Report)>,
}
/// Every component retains its unresolved entries. Budgets are explicit per
/// stage; callers must not interpret one successful stage as the whole result.
pub fn inspect(model: &Model, tolerance_uv: f64, limits: Limits) -> Result<Report> {
    inspect_impl(
        model,
        tolerance_uv,
        limits,
        0,
        EmbeddingMode::Plain {
            compatibility: true,
        },
    )
}
/// Optional independent shared whole-chart oblique injectivity cell budget.
pub fn inspect_with_linear(
    model: &Model,
    tolerance_uv: f64,
    limits: Limits,
    max_linear_cells: usize,
) -> Result<Report> {
    inspect_impl(
        model,
        tolerance_uv,
        limits,
        max_linear_cells,
        EmbeddingMode::Plain {
            compatibility: false,
        },
    )
}
/// Explicit cap selection; per-cap budgets are independent of joint audit budgets.
pub fn inspect_sweep(
    model: &Model,
    tolerance_uv: f64,
    limits: Limits,
    max_linear_cells: usize,
    caps: &[usize],
    cap_limits: crate::sweep_cap_contacts::Budgets,
) -> Result<Report> {
    inspect_impl(
        model,
        tolerance_uv,
        limits,
        max_linear_cells,
        EmbeddingMode::Sweep {
            caps: (!caps.is_empty()).then_some((caps, cap_limits)),
            proposals: &[],
        },
    )
}
pub fn inspect_sweep_with_projections(
    model: &Model,
    tolerance_uv: f64,
    limits: Limits,
    max_linear_cells: usize,
    caps: &[usize],
    cap_limits: crate::sweep_cap_contacts::Budgets,
    proposals: &[Option<[[i8; 3]; 2]>],
) -> Result<Report> {
    inspect_impl(
        model,
        tolerance_uv,
        limits,
        max_linear_cells,
        EmbeddingMode::Sweep {
            caps: (!caps.is_empty()).then_some((caps, cap_limits)),
            proposals,
        },
    )
}
/// Which embedding audit runs: the plain closed-body audit, optionally in
/// compatibility mode, or the sweep audit with its caps, projection proposals
/// and sweep hull checks.
enum EmbeddingMode<'a> {
    Plain {
        compatibility: bool,
    },
    Sweep {
        caps: Option<(&'a [usize], crate::sweep_cap_contacts::Budgets)>,
        proposals: &'a [Option<[[i8; 3]; 2]>],
    },
}
/// Reuse the original-chart proof only after the actual retained topology
/// has passed exact boundary agreement and trim admission.
fn qualify_periodic_charts(
    model: &Model,
    agreement: &boundary_agreement::ExactReport,
    trim: &face_domain::TrimAudit,
    faces: &mut crate::face_injectivity::Report,
    max_cells: usize,
) -> (
    Vec<crate::boundary_hull_contact::Certificate>,
    Vec<[usize; 2]>,
) {
    let mut contacts = Vec::new();
    let mut disjoint = Vec::new();
    if !agreement.all_equal || !agreement.all_joins_exact || !trim.all_valid {
        return (contacts, disjoint);
    }
    let mut remaining = max_cells.saturating_sub(faces.linear_cells);
    let mut pairs = 0;
    for report in &mut faces.faces {
        let face = &model.faces[report.face];
        if report.absence_proven() || !(face.surface.periodic_u || face.surface.periodic_v) {
            continue;
        }
        let full_intervals = std::iter::once(face.outer)
            .chain(face.holes.iter().copied())
            .flat_map(|wire| &model.loops[wire].coedges)
            .all(|coedge| {
                coedge.trim().is_none_or(|trim| {
                    trim.curve_parameter == model.edges[coedge.edge].curve.domain()
                })
            });
        if full_intervals && remaining > 0 && pairs < max_cells {
            report.periodic_quotient =
                crate::feature_ops::region_pattern::qualification::periodic_charts::verify_active(
                    model,
                    report.face,
                    &mut remaining,
                    &mut pairs,
                    max_cells,
                )
                .unwrap_or(false);
        }
    }
    for shell in &model.shells {
        if remaining == 0 || pairs >= max_cells {
            break;
        }
        if !(2..=256).contains(&shell.faces.len()) {
            continue;
        }
        let shell_faces = shell.faces.iter().map(|f| f.face).collect::<Vec<_>>();
        if shell_faces.iter().any(|&i| {
            !trim.faces[i]
                .as_ref()
                .is_some_and(|r| r.winding.first() == Some(&Some(1)))
        }) {
            continue;
        }
        if let Ok(Some(cycle)) = crate::feature_ops::region_pattern::qualification::periodic_charts::radial_incidence::certify_cycle_contacts(
            model, &shell_faces, &mut remaining, &mut pairs, max_cells,
        ) {
            for i in shell_faces {
                faces.faces[i].periodic_quotient = true;
            }
            contacts.extend(cycle.shared);
            disjoint.extend(cycle.disjoint);
        }
    }
    faces.linear_cells = max_cells - remaining;
    faces.all_faces_injective = faces.faces.iter().all(|report| report.absence_proven());
    (contacts, disjoint)
}

fn inspect_impl(
    model: &Model,
    tolerance_uv: f64,
    limits: Limits,
    max_linear_cells: usize,
    mode: EmbeddingMode<'_>,
) -> Result<Report> {
    let (caps, proposals, sweep_hulls, compatibility) = match mode {
        EmbeddingMode::Plain { compatibility } => (None, &[][..], false, compatibility),
        EmbeddingMode::Sweep { caps, proposals } => (caps, proposals, true, false),
    };
    let mut parts = Stage::new(STAGE, 10);
    parts.step()?;
    // Includes connected shells, vertex fans, opposite edge uses and ownership.
    model.validate()?;
    if model.shells.is_empty() || model.shells.iter().any(|s| !s.closed || s.faces.is_empty()) {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Embedding audit requires nonempty closed shells",
        ));
    }
    let agreement = boundary_agreement::verify_exact(model, limits.exact_work)?;
    parts.step()?;
    let trim = face_domain::audit_trim_regions(
        model,
        tolerance_uv,
        limits.trim_pairs,
        limits.trim_cells,
        limits.trim_domain_cells,
    )?;
    parts.steps(2)?;
    let mut faces = if compatibility {
        crate::face_injectivity::inspect(model, limits.spans)?
    } else {
        crate::face_injectivity::inspect_with_projections(
            model,
            limits.spans,
            max_linear_cells,
            proposals,
        )?
    };
    let (mut hull_contacts, radial_disjoint) =
        qualify_periodic_charts(model, &agreement, &trim, &mut faces, max_linear_cells);
    let winding = trim.faces.iter().all(|r| {
        r.as_ref()
            .is_some_and(|r| r.winding.first() == Some(&Some(1)))
    });
    let exact_domain = agreement.all_equal
        && agreement.all_joins_exact
        && trim.all_valid
        && winding
        && faces.all_faces_injective;
    parts.step()?;
    if exact_domain && !sweep_hulls {
        // Bound certificate enumeration by the same lexicographic pair prefix.
        let mut visited = 0;
        let mut stage = Stage::new(STAGE, model.faces.len());
        'pairs: for a in 0..model.faces.len() {
            stage.step()?;
            for b in a + 1..model.faces.len() {
                if visited == limits.contacts.pairs {
                    break 'pairs;
                }
                visited += 1;
                if let Some(c) = crate::boundary_hull_contact::certify(model, [a, b]) {
                    hull_contacts.push(c);
                }
            }
        }
    }
    let mut cap_contacts = Vec::new();
    let mut allowed_caps = Vec::new();
    if let Some((caps, budget)) = caps {
        validate_cap_selection(caps, model.faces.len())?;
        // Recompute even when another stage is unresolved so diagnostics remain
        // observable, but never authorize a pair without joint prerequisites.
        for &cap in caps {
            let report = crate::sweep_cap_contacts::inspect_with_separation(
                model,
                cap,
                caps,
                budget,
                Some(faces.faces[cap].absence_proven()),
                exact_domain,
                &mut |_| false,
            )?;
            if exact_domain && report.cap_certified {
                for &[wall, edge] in &report.allowed_boundaries {
                    allowed_caps.push([cap, wall, edge]);
                }
            }
            cap_contacts.push((cap, report));
        }
    }
    parts.steps(5)?;
    let pairs = face_contacts::inspect_with_radial_certificates(
        model,
        tolerance_uv,
        limits.contacts,
        &hull_contacts,
        &allowed_caps,
        face_contacts::ContactModes {
            sweep_hulls: sweep_hulls || !allowed_caps.is_empty(),
            joint_exact_domain: exact_domain,
            prepared: None,
        },
        radial_disjoint,
    )?;
    if sweep_hulls {
        // Contacts are recomputed for the actual scalar traversal. Group gaps
        // can skip a large prefix without authorizing unvisited contacts.
        hull_contacts.extend(pairs.pairs.iter().filter_map(|pair| match &pair.boundary {
            Some(face_contacts::SharedBoundary::ExactHull(c)) => Some(c.clone()),
            _ => None,
        }));
    }
    let intersections = self_intersection::Report {
        absence_proven: faces.all_faces_injective && pairs.all_pairs_classified,
        faces,
        pairs,
    };
    let caps_proven = cap_contacts
        .iter()
        .all(|(_, r)| r.cap_certified && r.all_cap_wall_contacts_certified);
    let proven = agreement.all_equal
        && agreement.all_joins_exact
        && trim.all_valid
        && winding
        && intersections.absence_proven
        && caps_proven;
    Ok(Report {
        proven,
        hull_contacts,
        agreement,
        trim,
        intersections,
        cap_contacts,
    })
}

#[cfg(test)]
#[path = "boundary_embedding/tests/mod.rs"]
mod tests;

pub(crate) struct Inspector {
    model: std::sync::Arc<Model>,
    tolerance_uv: f64,
    limits: Limits,
    sweep_hulls: bool,
    caps: Option<(Vec<usize>, crate::sweep_cap_contacts::Budgets)>,
    cap_next: usize,
    agreement: Option<boundary_agreement::ExactReport>,
    trim: Option<face_domain::TrimAudit>,
    face_work: Option<crate::face_injectivity::Inspector>,
    max_linear_cells: usize,
    faces: Option<crate::face_injectivity::Report>,
    contact_work: Option<face_contacts::Inspector>,
    result: Option<Report>,
    hull_contacts: Vec<crate::boundary_hull_contact::Certificate>,
    radial_disjoint: Vec<[usize; 2]>,
    cover: Option<crate::face_contact_groups::Cover>,
    cover_cells: usize,
    cap_contacts: Vec<(usize, crate::sweep_cap_contacts::Report)>,
    allowed_caps: Vec<[usize; 3]>,
    exact_domain: bool,
    winding: bool,
    prepared: bool,
    failed: bool,
}
fn validate_cap_selection(caps: &[usize], face_count: usize) -> Result<()> {
    if !(1..=16).contains(&caps.len()) || caps.iter().any(|&cap| cap >= face_count) {
        return Err(Error::new("BREP_SWEEP_CAP_CONTACT_INVALID", "Select 1..16 existing cap faces"));
    }
    Ok(())
}

impl Inspector {
    pub(crate) fn new(
        model: std::sync::Arc<Model>,
        tolerance_uv: f64,
        limits: Limits,
        max_linear_cells: usize,
        caps: Option<(Vec<usize>, crate::sweep_cap_contacts::Budgets)>,
        proposals: Vec<Option<[[i8; 3]; 2]>>,
        sweep_hulls: bool,
    ) -> Result<Self> {
        // Includes connected shells, vertex fans, opposite edge uses and ownership.
        model.validate()?;
        if model.shells.is_empty() || model.shells.iter().any(|s| !s.closed || s.faces.is_empty()) {
            return Err(Error::new(
                "BREP_INVALID_INPUT",
                "Embedding audit requires nonempty closed shells",
            ));
        }
        if let Some((selected, _)) = &caps {
            validate_cap_selection(selected, model.faces.len())?;
        }
        let mut parts = Stage::new(STAGE, 2);
        parts.step()?;
        let agreement = boundary_agreement::verify_exact(&model, limits.exact_work)?;
        parts.step()?;
        let trim = face_domain::audit_trim_regions(
            &model,
            tolerance_uv,
            limits.trim_pairs,
            limits.trim_cells,
            limits.trim_domain_cells,
        )?;
        let face_work = crate::face_injectivity::Inspector::new(
            model.clone(),
            limits.spans,
            max_linear_cells,
            proposals,
        )?;
        Ok(Self {
            model,
            tolerance_uv,
            limits,
            sweep_hulls,
            caps,
            cap_next: 0,
            agreement: Some(agreement),
            trim: Some(trim),
            face_work: Some(face_work),
            max_linear_cells,
            faces: None,
            contact_work: None,
            result: None,
            hull_contacts: vec![],
            radial_disjoint: Vec::new(),
            cover: None,
            cover_cells: 0,
            cap_contacts: vec![],
            allowed_caps: vec![],
            exact_domain: false,
            winding: false,
            prepared: false,
            failed: false,
        })
    }
    pub(crate) fn finished(&self) -> bool {
        self.result.is_some()
    }
    pub(crate) fn advance(&mut self, max_units: usize) -> Result<usize> {
        if !(1..=100_000).contains(&max_units) {
            return Err(Error::new(
                "BREP_BOUNDARY_STEP",
                "Use a positive bounded boundary step",
            ));
        }
        if self.failed {
            return Err(Error::new(
                "BREP_BOUNDARY_FAILED",
                "Discard a failed boundary audit",
            ));
        }
        let result = self.advance_inner(max_units);
        self.failed = result.is_err();
        result
    }
    fn advance_inner(&mut self, max_units: usize) -> Result<usize> {
        if self.finished() {
            return Ok(0);
        }
        let mut parts = Stage::new(STAGE, 3);
        if let Some(work) = &mut self.face_work {
            parts.step()?;
            let used = work.advance(max_units)?;
            if work.finished() {
                self.faces = Some(self.face_work.take().unwrap().finish()?);
            }
            return Ok(used);
        }
        if !self.prepared {
            let model = self.model.as_ref();
            let limits = self.limits;
            let sweep_hulls = self.sweep_hulls;
            let faces = self.faces.as_mut().unwrap();
            let (mut hull_contacts, radial_disjoint) = qualify_periodic_charts(
                model,
                self.agreement.as_ref().unwrap(),
                self.trim.as_ref().unwrap(),
                faces,
                self.max_linear_cells,
            );
            let winding = self.trim.as_ref().unwrap().faces.iter().all(|r| {
                r.as_ref()
                    .is_some_and(|r| r.winding.first() == Some(&Some(1)))
            });
            let exact_domain = self.agreement.as_ref().unwrap().all_equal
                && self.agreement.as_ref().unwrap().all_joins_exact
                && self.trim.as_ref().unwrap().all_valid
                && winding
                && faces.all_faces_injective;
            if exact_domain && !sweep_hulls {
                // Bound certificate enumeration by the same lexicographic pair prefix.
                let mut visited = 0;
                parts.after(1, 1)?;
                let mut stage = Stage::new(STAGE, model.faces.len());
                'pairs: for a in 0..model.faces.len() {
                    stage.step()?;
                    for b in a + 1..model.faces.len() {
                        if visited == limits.contacts.pairs {
                            break 'pairs;
                        }
                        visited += 1;
                        if let Some(c) = crate::boundary_hull_contact::certify(&self.model, [a, b])
                        {
                            hull_contacts.push(c);
                        }
                    }
                }
            }
            // One original-pole cover shared by caps and the subsequent pair audit.
            // This is native same-invocation reuse, never a supplied certificate.
            let (cover, cover_cells) = if sweep_hulls
                && model.faces.len() > 1
                && (1..=1_000_000).contains(&limits.contacts.cells)
            {
                crate::face_contact_groups::Cover::prepare(&self.model, limits.contacts.cells)
            } else {
                (None, 0)
            };
            let cap_contacts = Vec::new();
            let allowed_caps = Vec::new();
            self.winding = winding;
            self.exact_domain = exact_domain;
            self.hull_contacts = hull_contacts;
            self.radial_disjoint = radial_disjoint;
            self.cover = cover;
            self.cover_cells = cover_cells;
            self.cap_contacts = cap_contacts;
            self.allowed_caps = allowed_caps;
            self.prepared = true;
            return Ok(1);
        }
        if let Some((caps, budget)) = &self.caps {
            if self.cap_next < caps.len() {
                let cap = caps[self.cap_next];
                let report = crate::sweep_cap_contacts::inspect_with_separation(
                    &self.model,
                    cap,
                    caps,
                    *budget,
                    Some(self.faces.as_ref().unwrap().faces[cap].absence_proven()),
                    self.exact_domain,
                    &mut |wall| {
                        if !self.exact_domain || self.cover_cells >= self.limits.contacts.cells {
                            return false;
                        }
                        let Some(cover) = &self.cover else {
                            return false;
                        };
                        self.cover_cells += 1;
                        cover.pair_separated(cap, wall) == Some(true)
                    },
                )?;
                if self.exact_domain && report.cap_certified {
                    for &[wall, edge] in &report.allowed_boundaries {
                        self.allowed_caps.push([cap, wall, edge]);
                    }
                }
                self.cap_contacts.push((cap, report));
                self.cap_next += 1;
                return Ok(1);
            }
        }
        if self.contact_work.is_none() {
            self.contact_work = Some(
                face_contacts::Inspector::new(
                    self.model.clone(),
                    self.tolerance_uv,
                    self.limits.contacts,
                    self.hull_contacts.clone(),
                    std::mem::take(&mut self.allowed_caps),
                    crate::face_contacts::ContactModes {
                        sweep_hulls: self.sweep_hulls,
                        joint_exact_domain: self.exact_domain,
                        prepared: self
                            .sweep_hulls
                            .then(|| (self.cover.take(), self.cover_cells)),
                    },
                )?
                .with_radial_separation(std::mem::take(&mut self.radial_disjoint)),
            );
            return Ok(1);
        }
        let work = self.contact_work.as_mut().unwrap();
        parts.after(1, 2)?;
        let used = work.advance(max_units)?;
        if work.finished() {
            let pairs = self.contact_work.take().unwrap().finish()?;
            if self.sweep_hulls {
                self.hull_contacts.extend(pairs.pairs.iter().filter_map(
                    |pair| match &pair.boundary {
                        Some(face_contacts::SharedBoundary::ExactHull(c)) => Some(c.clone()),
                        _ => None,
                    },
                ));
            }
            let faces = self.faces.take().unwrap();
            let intersections = self_intersection::Report {
                absence_proven: faces.all_faces_injective && pairs.all_pairs_classified,
                faces,
                pairs,
            };
            let agreement = self.agreement.take().unwrap();
            let trim = self.trim.take().unwrap();
            let caps_proven = self
                .cap_contacts
                .iter()
                .all(|(_, r)| r.cap_certified && r.all_cap_wall_contacts_certified);
            let proven = agreement.all_equal
                && agreement.all_joins_exact
                && trim.all_valid
                && self.winding
                && intersections.absence_proven
                && caps_proven;
            self.result = Some(Report {
                proven,
                hull_contacts: std::mem::take(&mut self.hull_contacts),
                agreement,
                trim,
                intersections,
                cap_contacts: std::mem::take(&mut self.cap_contacts),
            });
        }
        Ok(used)
    }
    pub(crate) fn finish(self) -> Result<Report> {
        if self.failed {
            return Err(Error::new(
                "BREP_BOUNDARY_FAILED",
                "Discard a failed boundary audit",
            ));
        }
        self.result.ok_or_else(|| {
            Error::new(
                "BREP_BOUNDARY_PENDING",
                "Complete every boundary phase before requesting a report",
            )
        })
    }
}

#[cfg(test)]
fn frozen_inspect_impl(
    model: &Model,
    tolerance_uv: f64,
    limits: Limits,
    max_linear_cells: usize,
    caps: Option<(&[usize], crate::sweep_cap_contacts::Budgets)>,
    proposals: &[Option<[[i8; 3]; 2]>],
    sweep_hulls: bool,
) -> Result<Report> {
    // Includes connected shells, vertex fans, opposite edge uses and ownership.
    model.validate()?;
    if model.shells.is_empty() || model.shells.iter().any(|s| !s.closed || s.faces.is_empty()) {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Embedding audit requires nonempty closed shells",
        ));
    }
    let agreement = boundary_agreement::verify_exact(model, limits.exact_work)?;
    let trim = face_domain::audit_trim_regions(
        model,
        tolerance_uv,
        limits.trim_pairs,
        limits.trim_cells,
        limits.trim_domain_cells,
    )?;
    let mut faces = crate::face_injectivity::inspect_with_projections(
        model,
        limits.spans,
        max_linear_cells,
        proposals,
    )?;
    let (mut hull_contacts, radial_disjoint) =
        qualify_periodic_charts(model, &agreement, &trim, &mut faces, max_linear_cells);
    let winding = trim.faces.iter().all(|r| {
        r.as_ref()
            .is_some_and(|r| r.winding.first() == Some(&Some(1)))
    });
    let exact_domain = agreement.all_equal
        && agreement.all_joins_exact
        && trim.all_valid
        && winding
        && faces.all_faces_injective;
    if exact_domain && !sweep_hulls {
        // Bound certificate enumeration by the same lexicographic pair prefix.
        let mut visited = 0;
        'pairs: for a in 0..model.faces.len() {
            for b in a + 1..model.faces.len() {
                if visited == limits.contacts.pairs {
                    break 'pairs;
                }
                visited += 1;
                if let Some(c) = crate::boundary_hull_contact::certify(model, [a, b]) {
                    hull_contacts.push(c);
                }
            }
        }
    }
    // One original-pole cover shared by caps and the subsequent pair audit.
    // This is native same-invocation reuse, never a supplied certificate.
    let (cover, mut cover_cells) =
        if sweep_hulls && model.faces.len() > 1 && (1..=1_000_000).contains(&limits.contacts.cells)
        {
            crate::face_contact_groups::Cover::prepare(model, limits.contacts.cells)
        } else {
            (None, 0)
        };
    let mut cap_contacts = Vec::new();
    let mut allowed_caps = Vec::new();
    if let Some((caps, budget)) = caps {
        validate_cap_selection(caps, model.faces.len())?;
        // Recompute even when another stage is unresolved so diagnostics remain
        // observable, but never authorize a pair without joint prerequisites.
        for &cap in caps {
            let report = crate::sweep_cap_contacts::inspect_with_separation(
                model,
                cap,
                caps,
                budget,
                Some(faces.faces[cap].absence_proven()),
                exact_domain,
                &mut |wall| {
                    if !exact_domain || cover_cells >= limits.contacts.cells {
                        return false;
                    }
                    let Some(cover) = &cover else {
                        return false;
                    };
                    cover_cells += 1;
                    cover.pair_separated(cap, wall) == Some(true)
                },
            )?;
            if exact_domain && report.cap_certified {
                for &[wall, edge] in &report.allowed_boundaries {
                    allowed_caps.push([cap, wall, edge]);
                }
            }
            cap_contacts.push((cap, report));
        }
    }
    let pairs = face_contacts::inspect_with_radial_certificates(
        model,
        tolerance_uv,
        limits.contacts,
        &hull_contacts,
        &allowed_caps,
        face_contacts::ContactModes {
            sweep_hulls: sweep_hulls || !allowed_caps.is_empty(),
            joint_exact_domain: exact_domain,
            prepared: sweep_hulls.then_some((cover, cover_cells)),
        },
        radial_disjoint,
    )?;
    if sweep_hulls {
        // Contacts are recomputed for the actual scalar traversal. Group gaps
        // can skip a large prefix without authorizing unvisited contacts.
        hull_contacts.extend(pairs.pairs.iter().filter_map(|pair| match &pair.boundary {
            Some(face_contacts::SharedBoundary::ExactHull(c)) => Some(c.clone()),
            _ => None,
        }));
    }
    let intersections = self_intersection::Report {
        absence_proven: faces.all_faces_injective && pairs.all_pairs_classified,
        faces,
        pairs,
    };
    let caps_proven = cap_contacts
        .iter()
        .all(|(_, r)| r.cap_certified && r.all_cap_wall_contacts_certified);
    let proven = agreement.all_equal
        && agreement.all_joins_exact
        && trim.all_valid
        && winding
        && intersections.absence_proven
        && caps_proven;
    Ok(Report {
        proven,
        hull_contacts,
        agreement,
        trim,
        intersections,
        cap_contacts,
    })
}

#[cfg(test)]
#[path = "boundary_embedding/tests/incremental_tests.rs"]
mod incremental_tests;
