//! Full-interval edge/pcurve lift checks, distinct from sampled validation.
use crate::Model;
use nurbs_core::{
    Error, Result,
    curve_surface_agreement::{self, Status},
    numerics::progress::Stage,
};

pub(crate) mod complete;
mod lifts;
pub(crate) use lifts::periodic_lifts;
#[derive(Clone, Debug)]
pub struct BoundaryUse {
    pub face: usize,
    pub wire: usize,
    pub coedge: usize,
    pub edge: usize,
    pub status: Status,
    pub witness: Option<f64>,
    pub witness_distance: Option<[f64; 2]>,
}
#[derive(Clone, Debug)]
pub struct Report {
    /// Every requested use relation was proved. Explicit trim metadata can
    /// request a subrange; this flag does not grant whole-boundary coverage,
    /// self-intersection or volume validity.
    pub complete: bool,
    pub cells: usize,
    pub uses: Vec<BoundaryUse>,
}

fn trim_nodes(
    model: &Model,
    face: &crate::Face,
    coedge: &crate::Coedge,
) -> Result<Option<[[f64; 2]; 2]>> {
    let Some(trim) = coedge.trim() else {
        return Ok(None);
    };
    trim.validate()?;
    let edge = &model.edges[coedge.edge].curve;
    let domains = [edge.domain(), coedge.pcurve.domain()];
    let parameters = [trim.curve_parameter, trim.pcurve_parameter];
    for (parameter, domain) in parameters.iter().zip(domains) {
        if parameter
            .iter()
            .any(|value| *value < domain[0] || *value > domain[1])
        {
            return Err(Error::new(
                "BREP_TRIM_DOMAIN",
                "Coedge trim interval must lie inside its original curve domain",
            ));
        }
    }
    let nodes = std::array::from_fn(|end| std::array::from_fn(|axis| parameters[axis][end]));
    if periodic_lifts(&face.surface, &coedge.pcurve, trim.pcurve_parameter)? != trim.periodic_lift {
        return Err(Error::new(
            "BREP_TRIM_PERIODIC_LIFT",
            "Coedge periodic lift does not match its authored pcurve endpoint",
        ));
    }
    Ok(Some(nodes))
}

/// A shared budget includes both uses of each edge. Unprocessed uses are
/// explicitly unresolved. The model is immutable. Structural validation remains
/// mandatory. Every requested relation receives a continuous check; an authored
/// trim subrange remains partial and does not certify the rest of the boundary.
pub fn verify(model: &Model, max_cells: usize) -> Result<Report> {
    model.validate_boundary_diagnostic_inputs()?;
    verify_for_defects(model, max_cells)
}

/// Diagnostic entry for classifying an already defective model. Structural
/// admission is deliberately not used as a pre-filter for defect reporting.
pub(crate) fn verify_for_defects(model: &Model, max_cells: usize) -> Result<Report> {
    if max_cells == 0 || max_cells > 1_000_000 {
        return Err(Error::new(
            "BREP_AGREEMENT_BUDGET",
            "Boundary agreement budget must be in 1..1000000",
        ));
    }
    let total_coedges: usize = model
        .faces
        .iter()
        .flat_map(|f| std::iter::once(&f.outer).chain(&f.holes))
        .map(|&w| model.loops[w].coedges.len())
        .sum();
    let mut report = Report {
        complete: true,
        cells: 0,
        uses: Vec::with_capacity(total_coedges),
    };
    let mut stage = Stage::new("boundary check", model.faces.len());
    for (face_id, face) in model.faces.iter().enumerate() {
        stage.step()?;
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            for (coedge_id, coedge) in model.loops[wire].coedges.iter().enumerate() {
                let mut entry = BoundaryUse {
                    face: face_id,
                    wire,
                    coedge: coedge_id,
                    edge: coedge.edge,
                    status: Status::Unresolved,
                    witness: None,
                    witness_distance: None,
                };
                let nodes = trim_nodes(model, face, coedge)?;
                if report.cells < max_cells {
                    let budget = (max_cells - report.cells).min(100_000);
                    let checked = check_use(model, face, coedge, nodes, budget)?;
                    report.cells += checked.1;
                    entry.status = checked.0;
                    entry.witness = checked.2;
                    entry.witness_distance = checked.3;
                }
                report.complete &= entry.status == Status::WithinTolerance;
                report.uses.push(entry);
            }
        }
    }
    Ok(report)
}
fn check_use(
    model: &Model,
    face: &crate::Face,
    coedge: &crate::Coedge,
    nodes: Option<[[f64; 2]; 2]>,
    budget: usize,
) -> Result<(Status, usize, Option<f64>, Option<[f64; 2]>)> {
    // trim_nodes has already checked authored domains and periodic lifts.
    // A full, increasing physical correspondence is exactly the normalized
    // edge-to-pcurve traversal, including reflection of a reversed 3D use.
    // The whole-use verifier can split it at the *literal* shared knots.
    // Generic dyadic bisection would straddle non-dyadic breaks indefinitely.
    let edge = &model.edges[coedge.edge].curve;
    let [a, b] = edge.domain();
    let [u, v] = coedge.pcurve.domain();
    let nodes = nodes.filter(|relation| *relation != [[a, u], [b, v]]);
    let checked = if let Some(nodes) = nodes {
        let checked = curve_surface_agreement::verify_parameter_correspondence(
            &model.edges[coedge.edge].curve,
            &coedge.pcurve,
            &face.surface,
            &nodes,
            coedge.reversed,
            model.tolerance_mm,
            budget,
        )?;
        (checked.status, checked.cells, None, None)
    } else {
        let checked = curve_surface_agreement::verify(
            &model.edges[coedge.edge].curve,
            &coedge.pcurve,
            &face.surface,
            coedge.reversed,
            model.tolerance_mm,
            budget,
        )?;
        (
            checked.status,
            checked.cells,
            checked.witness,
            checked.witness_distance,
        )
    };
    Ok(checked)
}
/// One original use, already structurally validated by the calling owner.
pub(crate) fn verify_authored_use(
    model: &Model,
    face: usize,
    wire: usize,
    slot: usize,
    budget: usize,
) -> Result<(Status, usize)> {
    let face = &model.faces[face];
    let coedge = &model.loops[wire].coedges[slot];
    let nodes = trim_nodes(model, face, coedge)?;
    let checked = check_use(model, face, coedge, nodes, budget)?;
    Ok((checked.0, checked.1))
}
#[derive(Clone, Debug)]
pub struct ExactPointWitness {
    /// Normalized forward pcurve clock; C alone follows the coedge reversal.
    pub normalized_parameter: f64,
    pub result: cad_predicates::SplinePointLiftDecision,
}
#[derive(Clone, Debug)]
pub struct ExactUse {
    pub face: usize,
    pub wire: usize,
    pub coedge: usize,
    pub edge: usize,
    /// None for an unsupported representation or an unvisited use.
    pub decision: Option<cad_predicates::BezierIdentityDecision>,
    /// Point-only diagnostic. Equality here never grants whole-edge identity.
    pub point_witness: Option<ExactPointWitness>,
}
#[derive(Clone, Debug)]
pub struct ExactReport {
    pub all_equal: bool,
    /// Endpoint closure alone does not establish simple trim regions.
    pub joins: Vec<(usize, usize, Option<bool>)>,
    pub all_joins_exact: bool,
    pub work: u64,
    pub uses: Vec<ExactUse>,
}
impl ExactReport {
    /// A whole-curve or point-only exact difference refutes complete identity.
    /// Its absence does not prove equality on any unvisited interval.
    pub fn has_exact_counterexample(&self) -> bool {
        self.uses.iter().any(|u| {
            u.decision
                .as_ref()
                .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Different)
                || u.point_witness.as_ref().is_some_and(|w| {
                    w.result.point_equality == cad_predicates::BezierIdentity::Different
                })
        })
    }
}
/// Exact edge/lift identity on each requested use (explicit trims cover only
/// their declared intervals). Distinct from tolerance agreement. This alone is
/// not a certificate of valid trim regions, embedding or solid volume.
pub fn verify_exact(model: &Model, max_work: u64) -> Result<ExactReport> {
    model.validate_boundary_diagnostic_inputs()?;
    if max_work == 0 || max_work > cad_predicates::MAX_WORK {
        return Err(Error::new(
            "BREP_AGREEMENT_BUDGET",
            "Exact boundary work must be in 1..1000000",
        ));
    }
    let total_wires: usize = model.faces.iter().map(|f| 1 + f.holes.len()).sum();
    let total_coedges: usize = model
        .faces
        .iter()
        .flat_map(|f| std::iter::once(&f.outer).chain(&f.holes))
        .map(|&w| model.loops[w].coedges.len())
        .sum();
    let mut report = ExactReport {
        all_equal: true,
        joins: Vec::with_capacity(total_wires),
        all_joins_exact: true,
        work: 0,
        uses: Vec::with_capacity(total_coedges),
    };
    let mut curves = Vec::new();
    let mut jobs = Vec::new();
    for (face_id, face) in model.faces.iter().enumerate() {
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            curves.clear();
            curves.extend(model.loops[wire].coedges.iter().map(|c| c.pcurve.clone()));
            let coedges = &model.loops[wire].coedges;
            let ranges = coedges
                .iter()
                .map(|c| {
                    c.trim()
                        .map_or_else(|| c.pcurve.domain(), |t| t.pcurve_parameter)
                })
                .collect::<Vec<_>>();
            // The authored lift describes the endpoint's sheet. Literal joins
            // in the same chart need no periodic equivalence proof.
            let mut closed = None;
            if curves.iter().zip(&ranges).all(|(c, r)| c.domain() == *r) {
                closed = nurbs_core::trim_domain::exact_loop_joins(&curves)?;
            }
            if closed.is_none() {
                let joins = nurbs_core::trim_domain::exact_trimmed_loop_joins(
                    &curves,
                    &ranges,
                    max_work - report.work,
                )?;
                report.work += joins.work_used;
                closed = joins.closed;
            }
            report.all_joins_exact &= closed == Some(true);
            report.joins.push((face_id, wire, closed));
            for (coedge_id, coedge) in model.loops[wire].coedges.iter().enumerate() {
                jobs.push((report.uses.len(), face_id, coedge));
                report.uses.push(ExactUse {
                    face: face_id,
                    wire,
                    coedge: coedge_id,
                    edge: coedge.edge,
                    decision: None,
                    point_witness: None,
                });
            }
        }
    }
    // Run simpler traversals first without dividing their proof budgets.
    // This preserves exact total-work admission and original output ordering.
    jobs.sort_by_key(|(_, face, c)| {
        let s = &model.faces[*face].surface;
        (
            c.pcurve.degree != 1,
            s.degree_u + s.degree_v + c.pcurve.degree + model.edges[c.edge].curve.degree,
        )
    });
    let mut stage = Stage::new("boundary check", jobs.len());
    for (index, face, coedge) in jobs {
        stage.step()?;
        let decision = if report.work < max_work {
            if let Some(trim) = coedge.trim() {
                trim_nodes(model, &model.faces[face], coedge)?;
                let curve = &model.edges[coedge.edge].curve;
                let surface = &model.faces[face].surface;
                if trim.periodic_lift != [[0; 2]; 2]
                    && trim.curve_parameter == curve.domain()
                    && trim.pcurve_parameter == coedge.pcurve.domain()
                {
                    curve_surface_agreement::verify_exact(
                        curve,
                        &coedge.pcurve,
                        surface,
                        coedge.reversed,
                        max_work - report.work,
                    )?
                } else {
                    let proof = curve_surface_agreement::verify_exact_trimmed(
                        curve,
                        &coedge.pcurve,
                        surface,
                        coedge.reversed,
                        trim.curve_parameter,
                        trim.pcurve_parameter,
                        max_work - report.work,
                    )?;
                    if proof.is_none() && trim.curve_parameter == curve.domain() {
                        restricted_periodic_lift(
                            curve,
                            coedge,
                            surface,
                            trim.pcurve_parameter,
                            &mut report.work,
                            max_work,
                        )?
                    } else {
                        proof
                    }
                }
            } else {
                curve_surface_agreement::verify_exact(
                    &model.edges[coedge.edge].curve,
                    &coedge.pcurve,
                    &model.faces[face].surface,
                    coedge.reversed,
                    max_work - report.work,
                )?
            }
        } else {
            None
        };
        if let Some(d) = &decision {
            report.work += d.work_used;
        }
        if decision.is_none() && coedge.trim().is_none() && report.work < max_work {
            let witness = curve_surface_agreement::verify_exact_point(
                &model.edges[coedge.edge].curve,
                &coedge.pcurve,
                &model.faces[face].surface,
                coedge.reversed,
                0.5,
                max_work - report.work,
            )?;
            if let Some(w) = &witness {
                report.work += w.work_used;
            }
            report.uses[index].point_witness = witness.map(|result| ExactPointWitness {
                normalized_parameter: 0.5,
                result,
            });
        }
        report.all_equal &= decision
            .as_ref()
            .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal);
        report.uses[index].decision = decision;
    }
    Ok(report)
}
/// The interval is bound to a complete original world edge by the caller.
/// Exact restriction preserves the UV clock, including its traversal direction.
pub(crate) fn restricted_periodic_lift(
    curve: &crate::Curve,
    coedge: &crate::Coedge,
    surface: &crate::Surface,
    [a, b]: [f64; 2],
    work: &mut u64,
    limit: u64,
) -> Result<Option<cad_predicates::BezierIdentityDecision>> {
    let range = [a.min(b), a.max(b)];
    if !(surface.periodic_u || surface.periodic_v)
        || coedge.pcurve.periodic
        || range == coedge.pcurve.domain()
        || *work == limit
    {
        return Ok(None);
    }
    let restriction = nurbs_core::editing::exact_curve_merge::clamp_exact_curve_on(
        &coedge.pcurve,
        range,
        limit - *work,
    )?;
    *work += restriction.work_used;
    let Some(pcurve) = restriction.curve.filter(|_| *work < limit) else {
        return Ok(None);
    };
    curve_surface_agreement::verify_exact(
        curve,
        &pcurve,
        surface,
        coedge.reversed ^ (a > b),
        limit - *work,
    )
}

#[cfg(test)]
mod tests;

/// Exact evidence and tolerance agreement have separate, explicit work ledgers.
pub struct QualifiedReport {
    pub exact: ExactReport,
    pub agreement: Report,
}
/// Recompute exact identities on the actual immutable model first. Equal uses
/// have zero geometric residual; unsupported/different/indeterminate uses still
/// require the original whole-interval tolerance check. Never accept endpoints,
/// a shell flag, or a partial exact report as evidence for an unprocessed use.
pub fn verify_with_exact(
    model: &Model,
    max_cells: usize,
    max_work: u64,
) -> Result<QualifiedReport> {
    if !(1..=1000000).contains(&max_cells) {
        return Err(Error::new(
            "BREP_AGREEMENT_BUDGET",
            "Boundary agreement budget must be in 1..1000000",
        ));
    }
    let exact = verify_exact(model, max_work)?;
    let mut agreement = Report {
        complete: true,
        cells: 0,
        uses: Vec::with_capacity(exact.uses.len()),
    };
    for u in &exact.uses {
        let mut entry = BoundaryUse {
            face: u.face,
            wire: u.wire,
            coedge: u.coedge,
            edge: u.edge,
            status: Status::Unresolved,
            witness: None,
            witness_distance: None,
        };
        if u.decision
            .as_ref()
            .is_some_and(|p| p.outcome == cad_predicates::BezierIdentity::Equal)
        {
            entry.status = Status::WithinTolerance;
        } else if agreement.cells < max_cells {
            let c = &model.loops[u.wire].coedges[u.coedge];
            let face = &model.faces[u.face];
            let (status, cells, t, error) = check_use(
                model,
                face,
                c,
                trim_nodes(model, face, c)?,
                (max_cells - agreement.cells).min(100000),
            )?;
            agreement.cells += cells;
            entry.status = status;
            entry.witness = t;
            entry.witness_distance = error;
        }
        agreement.complete &= entry.status == Status::WithinTolerance;
        agreement.uses.push(entry);
    }
    Ok(QualifiedReport { exact, agreement })
}
