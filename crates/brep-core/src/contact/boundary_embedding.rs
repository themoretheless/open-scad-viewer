//! Joint evidence for a closed embedded boundary. Material roles, nesting and
//! outward orientation are deliberately separate requirements for solid volume.
pub mod regularity;
mod retained_rectangles;
pub use retained_rectangles::{RectangleRestriction, RetainedRectangleReport, inspect_retained_rectangles};
use crate::{Error, Model, Result, boundary_agreement, face_contacts, face_domain, self_intersection};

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
    pub local_contact_faces: Vec<usize>,
    pub hull_contacts: Vec<crate::boundary_hull_contact::Certificate>,
    pub agreement: boundary_agreement::ExactReport,
    pub trim: face_domain::TrimAudit,
    pub intersections: self_intersection::Report,
    pub cap_contacts: Vec<(usize, crate::sweep_cap_contacts::Report)>,
}
/// Every component retains its unresolved entries. Budgets are explicit per
/// stage; callers must not interpret one successful stage as the whole result.
pub fn inspect(model: &Model, tolerance_uv: f64, limits: Limits) -> Result<Report> {
    inspect_impl(model, tolerance_uv, limits, 0, EmbeddingMode::Plain { compatibility: true })
}
/// Classify contacts on independently qualified face pairs for diagnostics.
/// Whole-body admission still requires exact geometry on every face.
pub fn inspect_local_contacts(model: &Model, tolerance_uv: f64, limits: Limits) -> Result<Report> {
    inspect_impl(model, tolerance_uv, limits, 0, EmbeddingMode::LocalContacts)
}
/// Audit the numeric trims and chart injectivity on a carrier-based boundary.
pub fn inspect_active_charts(
    model: &Model, tolerance_uv: f64, limits: Limits,
) -> Result<(boundary_agreement::ExactReport, face_domain::TrimAudit, crate::face_injectivity::Report)> {
    model.validate_active_edge_geometry()?;
    require_closed_shells(model)?;
    let agreement = boundary_agreement::verify_exact_active_edges(model, limits.exact_work)?;
    let trim = face_domain::audit_active_trim_regions(
        model, tolerance_uv, limits.trim_pairs, limits.trim_cells, limits.trim_domain_cells,
    )?;
    let faces = crate::face_injectivity::inspect_active(model, limits.spans)?;
    Ok((agreement, trim, faces))
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SupportPairEvidence {
    Disjoint,
    Unresolved,
}

pub struct SupportPairAudit {
    pub pairs: Vec<([usize; 2], SupportPairEvidence)>,
    pub total_pairs: usize,
    pub cells: usize,
}

/// Prove disjointness on the untrimmed supports, a superset of the active
/// faces. Shared boundaries and overlapping support hulls need a trim-aware
/// proof. Unvisited pairs are represented by the unreported suffix.
pub fn inspect_active_support_pairs(model: &Model, limits: face_contacts::Limits) -> Result<SupportPairAudit> {
    model.validate_active_edge_geometry()?;
    require_closed_shells(model)?;
    if !(1..=100_000).contains(&limits.pairs)
        || !(1..=1_000_000).contains(&limits.cells)
        || !(1..=100_000).contains(&limits.cells_per_pair)
    {
        return Err(Error::new("BREP_CONTACT_BUDGET", "Use positive bounded support-pair budgets"));
    }
    let n = model.faces.len();
    let mut out = SupportPairAudit {
        pairs: Vec::new(), total_pairs: n * n.saturating_sub(1) / 2, cells: 0,
    };
    let boxes: Vec<[[f64; 2]; 3]> = model.faces.iter().map(|face| {
        let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 3];
        for pole in face.surface.control_points.iter().flatten() {
            for (axis, [lo, hi]) in bounds.iter_mut().enumerate() {
                *lo = lo.min(pole[axis]);
                *hi = hi.max(pole[axis]);
            }
        }
        bounds
    }).collect();
    for a in 0..n {
        for b in a + 1..n {
            if out.pairs.len() == limits.pairs || out.cells == limits.cells {
                return Ok(out);
            }
            out.cells += 1;
            let mut separate = (0..3).any(|axis| {
                boxes[a][axis][1] < boxes[b][axis][0] || boxes[b][axis][1] < boxes[a][axis][0]
            });
            if !separate {
                let allowance = (limits.cells - out.cells).min(limits.cells_per_pair - 1);
                let (proved, used) = crate::control_hull_separation::inspect(
                    &model.faces[a].surface, &model.faces[b].surface, allowance,
                );
                separate = proved;
                out.cells += used;
            }
            let evidence = if separate { SupportPairEvidence::Disjoint } else { SupportPairEvidence::Unresolved };
            out.pairs.push(([a, b], evidence));
        }
    }
    Ok(out)
}
/// A coordinate plane can touch a patch only along its boundary row when
/// all poles lie on one side and one other complete row is strictly off
/// the plane. Multiple rows may coincide with the plane for G2 contact.
pub fn inspect_active_plane_row_contacts(
    model: &Model, max_work: u64,
) -> Result<Vec<([usize; 2], usize)>> {
    require_closed_shells(model)?;
    let evidence = boundary_agreement::verify_exact_active_edges(model, max_work)?;
    let exact_uses: std::collections::BTreeSet<_> = evidence.uses.iter()
        .filter(|entry| entry.decision.as_ref().is_some_and(|d| {
            d.outcome == cad_predicates::BezierIdentity::Equal
        }))
        .map(|entry| (entry.face, entry.edge)).collect();
    let mut owners = std::collections::BTreeMap::<usize, Vec<(usize, usize, f64)>>::new();
    for (face, f) in model.faces.iter().enumerate() {
        for axis in 0..3 {
            let offset = f.surface.control_points[0][0][axis];
            if !f.surface.control_points.iter().flatten().all(|pole| pole[axis] == offset) {
                continue;
            }
            for wire in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
                for coedge in &model.loops[wire].coedges {
                    if coedge.trim().is_none() && exact_uses.contains(&(face, coedge.edge)) {
                        owners.entry(coedge.edge).or_default().push((face, axis, offset));
                    }
                }
            }
        }
    }
    let mut contacts = Vec::new();
    for (face, f) in model.faces.iter().enumerate() {
        let patch = &f.surface;
        let knots = [&patch.knots_u, &patch.knots_v];
        let degree = [patch.degree_u, patch.degree_v];
        let size = [patch.control_points.len(), patch.control_points[0].len()];
        let periodic = [patch.periodic_u, patch.periodic_v];
        let domain: [[f64; 2]; 2] = std::array::from_fn(|i| {
            [knots[i][degree[i]], knots[i][size[i]]]
        });
        for coedge in &model.loops[f.outer].coedges {
            if coedge.trim().is_some() || !exact_uses.contains(&(face, coedge.edge)) {
                continue;
            }
            let Some(planes) = owners.get(&coedge.edge) else { continue };
            let p = &coedge.pcurve;
            let [start, end] = p.control_points.as_slice() else { continue };
            if p.degree != 1 || p.periodic { continue; }
            for fixed in 0..2 {
                let varying = 1 - fixed;
                if periodic[fixed] || size[fixed] != degree[fixed] + 1
                    || knots[fixed].iter().any(|v| !domain[fixed].contains(v))
                    || start[fixed] != end[fixed]
                    || ![domain[varying], [domain[varying][1], domain[varying][0]]]
                        .contains(&[start[varying], end[varying]]) {
                    continue;
                }
                let side = if start[fixed] == domain[fixed][0] { 0 }
                    else if start[fixed] == domain[fixed][1] { degree[fixed] }
                    else { continue };
                // Only the opposite boundary row has positive weight at
                // the opposite parameter endpoint. It also has positive
                // weight at every interior parameter of this Bézier axis.
                let opposite = degree[fixed] - side;
                let row = |j: usize| (0..size[varying]).map(move |i: usize| {
                    if fixed == 0 { &patch.control_points[j][i] }
                    else { &patch.control_points[i][j] }
                });
                for &(plane, axis, offset) in planes {
                    if face == plane || !row(side).all(|p| p[axis] == offset) {
                        continue;
                    }
                    let all = || patch.control_points.iter().flatten().map(|p| p[axis]);
                    if (all().all(|h| h >= offset) && row(opposite).all(|p| p[axis] > offset))
                        || (all().all(|h| h <= offset) && row(opposite).all(|p| p[axis] < offset))
                    {
                        contacts.push(([face.min(plane), face.max(plane)], coedge.edge));
                    }
                }
            }
        }
    }
    contacts.sort_unstable();
    contacts.dedup();
    Ok(contacts)
}
/// Search a numeric trim against the other face's complete support. Only
/// absence transfers to the trimmed pair. The caller must select a numeric
/// face whose material domain does not use symbolic endpoints.
pub(crate) fn inspect_trim_against_support(
    model: &Model, [trimmed, support]: [usize; 2], tolerance_uv: f64,
    cells: usize, domain_cells: usize,
) -> Result<nurbs_core::surface_contact_search::Report> {
    use nurbs_core::surface_contact_search::{self, DomainClassification, DomainClassifier};
    struct FullChart;
    impl DomainClassifier for FullChart {
        fn classify_domain(&self, _: [[f64; 2]; 2], _: usize) -> Result<DomainClassification> {
            Ok(DomainClassification { location: nurbs_core::trim_domain::Location::Inside, cells: 0 })
        }
    }
    let kept = face_domain::FaceDomain::new(model, trimmed, tolerance_uv)?;
    surface_contact_search::search_domains(
        &model.faces[trimmed].surface, &model.faces[support].surface,
        [&kept.region, &FullChart], cells, domain_cells,
    )
}
/// Return a shared vertex containing every possible contact of two complete
/// face supports. Presence of contact at that vertex is a separate claim.
pub fn inspect_active_support_vertex(model: &Model, faces: [usize; 2]) -> Result<Option<usize>> {
    model.validate_active_edge_geometry()?;
    require_closed_shells(model)?;
    if faces[0] == faces[1] || faces.iter().any(|&face| face >= model.faces.len()) {
        return Err(Error::new("BREP_INVALID_INPUT", "Select two existing distinct faces"));
    }
    Ok(crate::boundary_hull_contact::support_vertex_contact(model, faces))
}
/// Combine support localization with an exact lift of a boundary endpoint
/// from each incident face. The proof does not require whole-edge identity.
pub fn inspect_exact_active_vertex_contact(
    model: &Model, faces: [usize; 2], max_work: u64,
) -> Result<Option<usize>> {
    if !(1..=1_000_000).contains(&max_work) {
        return Err(Error::new("BREP_AGREEMENT_BUDGET", "Use a positive bounded vertex lift budget"));
    }
    let Some(vertex) = inspect_active_support_vertex(model, faces)? else {
        return Ok(None);
    };
    Ok(exact_vertex_lifts(model, faces, vertex, max_work)?.then_some(vertex))
}

pub(crate) fn exact_vertex_lifts(
    model: &Model, faces: [usize; 2], vertex: usize, max_work: u64,
) -> Result<bool> {
    let point = model.vertices[vertex].point.to_vec();
    let constant = crate::Curve {
        degree: 1, knots: vec![0., 0., 1., 1.],
        control_points: vec![point.clone(), point], weights: vec![1., 1.],
        periodic: false,
    };
    let mut remaining = max_work;
    for face in faces {
        let f = &model.faces[face];
        let mut confirmed = false;
        for c in std::iter::once(f.outer).chain(f.holes.iter().copied())
            .flat_map(|wire| &model.loops[wire].coedges)
        {
            let mut vertices = model.edges[c.edge].vertices;
            if c.reversed { vertices.reverse(); }
            let domain = c.pcurve.domain();
            let interval = c.trim().map_or(domain, |t| t.pcurve_parameter);
            for (end, v) in vertices.into_iter().enumerate() {
                if v != vertex || remaining == 0 { continue; }
                let t = if interval[end] == domain[0] { 0. }
                    else if interval[end] == domain[1] { 1. }
                    else { continue };
                if let Some(proof) = nurbs_core::curve_surface_agreement::verify_exact_point(
                    &constant, &c.pcurve, &f.surface, false, t, remaining,
                )? {
                    remaining -= proof.work_used;
                    confirmed |= proof.point_equality == cad_predicates::BezierIdentity::Equal;
                }
            }
            if confirmed { break; }
        }
        if !confirmed { return Ok(false); }
    }
    Ok(true)
}
#[path = "height_fiber_seam.rs"]
mod height_fiber_seam;

/// Exact contact on a common natural boundary of two patches with the
/// same strictly monotone height clock.
pub fn inspect_active_height_fiber_seams(
    model: &Model, max_work: u64,
) -> Result<Vec<([usize; 2], usize)>> {
    require_closed_shells(model)?;
    let agreement = boundary_agreement::verify_exact_active_edges(model, max_work)?;
    let mut owners = std::collections::BTreeMap::<usize, Vec<usize>>::new();
    for entry in agreement.uses {
        if entry.decision.is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal) {
            owners.entry(entry.edge).or_default().push(entry.face);
        }
    }
    let mut contacts = Vec::new();
    for (edge, faces) in owners {
        if let [a,b] = faces.as_slice() {
            if a != b && (height_fiber_seam::prove(model, [*a,*b], edge)
                || height_fiber_seam::prove_abutting_heights(model, [*a,*b], edge))
            {
                contacts.push(([(*a).min(*b), (*a).max(*b)], edge));
            }
        }
    }
    Ok(contacts)
}
/// Test admission when the caller only needs a verdict. A failed prerequisite
/// needs no trim or pair-contact search. Use inspect for a complete report.
pub fn is_proven(model: &Model, tolerance_uv: f64, limits: Limits) -> Result<bool> {
    Ok(admission(model, tolerance_uv, limits)? == Admission::Proven)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admission {
    BoundaryUnqualified,
    EmbeddingUnqualified,
    Proven,
}

pub fn admission(model: &Model, tolerance_uv: f64, limits: Limits) -> Result<Admission> {
    let agreement = inspect_boundary_agreement(model, limits.exact_work)?;
    if !agreement.all_equal || !agreement.all_joins_exact {
        return Ok(Admission::BoundaryUnqualified);
    }
    let report = inspect_after_agreement(
        model, tolerance_uv, limits, 0, EmbeddingMode::Plain { compatibility: true }, agreement,
    )?;
    Ok(if report.proven { Admission::Proven } else { Admission::EmbeddingUnqualified })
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
    LocalContacts,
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
) {
    if !agreement.all_equal || !agreement.all_joins_exact || !trim.all_valid {
        return;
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
                    trim.pcurve_parameter == coedge.pcurve.domain()
                        && trim.curve_parameter == model.edges[coedge.edge].curve.domain()
                })
            });
        if full_intervals && remaining > 0 && pairs < max_cells {
            report.periodic_quotient =
                crate::feature_ops::region_pattern::qualification::periodic_charts::verify(
                    model, report.face, &mut remaining, &mut pairs, max_cells,
                ).unwrap_or(false);
        }
    }
    faces.linear_cells = max_cells - remaining;
    faces.all_faces_injective = faces.faces.iter().all(|report| report.absence_proven());
}

fn inspect_impl(
    model: &Model,
    tolerance_uv: f64,
    limits: Limits,
    max_linear_cells: usize,
    mode: EmbeddingMode<'_>,
) -> Result<Report> {
    let agreement = inspect_boundary_agreement(model, limits.exact_work)?;
    inspect_after_agreement(model, tolerance_uv, limits, max_linear_cells, mode, agreement)
}

fn inspect_boundary_agreement(model: &Model, max_work: u64) -> Result<boundary_agreement::ExactReport> {
    // Includes connected shells, vertex fans, opposite edge uses and ownership.
    model.validate()?;
    require_closed_shells(model)?;
    boundary_agreement::verify_exact(model, max_work)
}

fn require_closed_shells(model: &Model) -> Result<()> {
    if model.shells.is_empty() || model.shells.iter().any(|s| !s.closed || s.faces.is_empty()) {
        return Err(Error::new(
            "BREP_INVALID_INPUT",
            "Embedding audit requires nonempty closed shells",
        ));
    }
    Ok(())
}

fn inspect_after_agreement(
    model: &Model,
    tolerance_uv: f64,
    limits: Limits,
    max_linear_cells: usize,
    mode: EmbeddingMode<'_>,
    agreement: boundary_agreement::ExactReport,
) -> Result<Report> {
    let (caps, proposals, sweep_hulls, compatibility) = match mode {
        EmbeddingMode::LocalContacts => (None, &[][..], false, true),
        EmbeddingMode::Plain { compatibility } => (None, &[][..], false, compatibility),
        EmbeddingMode::Sweep { caps, proposals } => (caps, proposals, true, false),
    };
    let trim = face_domain::audit_trim_regions(
        model,
        tolerance_uv,
        limits.trim_pairs,
        limits.trim_cells,
        limits.trim_domain_cells,
    )?;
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
    qualify_periodic_charts(model, &agreement, &trim, &mut faces, max_linear_cells);
    let winding = trim.faces.iter().all(|r| {
        r.as_ref()
            .is_some_and(|r| r.winding.first() == Some(&Some(1)))
    });
    let mut hull_contacts = Vec::new();
    let exact_domain = agreement.all_equal
        && agreement.all_joins_exact
        && trim.all_valid
        && winding
        && faces.all_faces_injective;
    let local_faces = if !exact_domain && matches!(mode, EmbeddingMode::LocalContacts) {
        let mut qualified = vec![false; model.faces.len()];
        for face in &faces.faces {
            qualified[face.face] = face.absence_proven()
                && trim.faces.get(face.face).and_then(Option::as_ref).is_some_and(|r|
                    r.valid == Some(true) && r.winding.first() == Some(&Some(1))
                );
        }
        for &(face, _, closed) in &agreement.joins {
            qualified[face] &= closed == Some(true);
        }
        for edge_use in &agreement.uses {
            qualified[edge_use.face] &= edge_use.decision.as_ref()
                .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal);
        }
        Some(qualified)
    } else {
        None
    };
    if !sweep_hulls && (exact_domain || local_faces.is_some()) {
        // Bound certificate enumeration by the same lexicographic pair prefix.
        let mut visited = 0;
        'pairs: for a in 0..model.faces.len() {
            for b in a + 1..model.faces.len() {
                if visited == limits.contacts.pairs {
                    break 'pairs;
                }
                visited += 1;
                if local_faces.as_ref().is_some_and(|qualified| !qualified[a] || !qualified[b]) {
                    continue;
                }
                if let Some(c) = crate::boundary_hull_contact::certify(model, [a, b]) {
                    hull_contacts.push(c);
                }
            }
        }
    }
    let mut cap_contacts = Vec::new();
    let mut allowed_caps = Vec::new();
    if let Some((caps, budget)) = caps {
        if caps.is_empty() || caps.len() > 16 {
            return Err(Error::new(
                "BREP_SWEEP_CAP_CONTACT_INVALID",
                "Select 1..16 cap faces",
            ));
        }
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
    let pairs = if sweep_hulls {
        face_contacts::inspect_with_sweep_certificates(
            model,
            tolerance_uv,
            limits.contacts,
            &hull_contacts,
            &allowed_caps,
            exact_domain,
        )?
    } else {
        face_contacts::inspect_with_certificates(
            model,
            tolerance_uv,
            limits.contacts,
            &hull_contacts,
            &allowed_caps,
            exact_domain,
        )?
    };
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
        local_contact_faces: local_faces.into_iter().flatten().enumerate()
            .filter_map(|(face, qualified)| qualified.then_some(face)).collect(),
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
    cover: Option<crate::face_contact_groups::Cover>,
    cover_cells: usize,
    cap_contacts: Vec<(usize, crate::sweep_cap_contacts::Report)>,
    allowed_caps: Vec<[usize; 3]>,
    exact_domain: bool,
    winding: bool,
    prepared: bool,
    failed: bool,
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
        let agreement = boundary_agreement::verify_exact(&model, limits.exact_work)?;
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
        if let Some(work) = &mut self.face_work {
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
            qualify_periodic_charts(
                model, self.agreement.as_ref().unwrap(), self.trim.as_ref().unwrap(),
                faces, self.max_linear_cells,
            );
            let winding = self.trim.as_ref().unwrap().faces.iter().all(|r| {
                r.as_ref()
                    .is_some_and(|r| r.winding.first() == Some(&Some(1)))
            });
            let mut hull_contacts = Vec::new();
            let exact_domain = self.agreement.as_ref().unwrap().all_equal
                && self.agreement.as_ref().unwrap().all_joins_exact
                && self.trim.as_ref().unwrap().all_valid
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
            self.cover = cover;
            self.cover_cells = cover_cells;
            self.cap_contacts = cap_contacts;
            self.allowed_caps = allowed_caps;
            if self
                .caps
                .as_ref()
                .is_some_and(|(caps, _)| caps.is_empty() || caps.len() > 16)
            {
                return Err(Error::new(
                    "BREP_SWEEP_CAP_CONTACT_INVALID",
                    "Select 1..16 cap faces",
                ));
            }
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
            self.contact_work = Some(face_contacts::Inspector::new(self.model.clone(), self.tolerance_uv, self.limits.contacts, self.hull_contacts.clone(), std::mem::take(&mut self.allowed_caps), crate::face_contacts::ContactModes { sweep_hulls: self.sweep_hulls, joint_exact_domain: self.exact_domain, prepared: self.sweep_hulls
                    .then(|| (self.cover.take(), self.cover_cells)) })?);
            return Ok(1);
        }
        let work = self.contact_work.as_mut().unwrap();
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
                local_contact_faces: Vec::new(),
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
    qualify_periodic_charts(model, &agreement, &trim, &mut faces, max_linear_cells);
    let winding = trim.faces.iter().all(|r| {
        r.as_ref()
            .is_some_and(|r| r.winding.first() == Some(&Some(1)))
    });
    let mut hull_contacts = Vec::new();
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
        if caps.is_empty() || caps.len() > 16 {
            return Err(Error::new(
                "BREP_SWEEP_CAP_CONTACT_INVALID",
                "Select 1..16 cap faces",
            ));
        }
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
    let pairs = if sweep_hulls {
        face_contacts::inspect_with_prepared_sweep_certificates(
            model,
            tolerance_uv,
            limits.contacts,
            &hull_contacts,
            &allowed_caps,
            exact_domain,
            (cover, cover_cells),
        )?
    } else {
        face_contacts::inspect_with_certificates(
            model,
            tolerance_uv,
            limits.contacts,
            &hull_contacts,
            &allowed_caps,
            exact_domain,
        )?
    };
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
        local_contact_faces: Vec::new(),
        proven,
        hull_contacts,
        agreement,
        trim,
        intersections,
        cap_contacts,
    })
}

#[cfg(test)]
#[path="boundary_embedding/tests/incremental_tests.rs"]
mod incremental_tests;
