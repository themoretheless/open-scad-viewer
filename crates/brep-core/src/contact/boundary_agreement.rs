//! Full-interval edge/pcurve lift checks, distinct from sampled validation.
use crate::Model;
use nurbs_core::{
    Error, Result,
    curve_surface_agreement::{self, Status},
};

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
    let nodes = std::array::from_fn(|end| {
        std::array::from_fn(|axis| parameters[axis][end])
    });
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
    for (face_id, face) in model.faces.iter().enumerate() {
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
                    let checked = check_use(model, face, coedge, nodes, model.tolerance_mm, budget)?;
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
    tolerance_mm: f64,
    budget: usize,
) -> Result<(Status, usize, Option<f64>, Option<[f64; 2]>)> {
    let checked = if let Some(mut nodes) = nodes {
        let reverse_world = if coedge.edge_interval().is_some() {
            if coedge.reversed {
                let [start, end] = &mut nodes;
                std::mem::swap(&mut start[0], &mut end[0]);
            }
            false
        } else {
            coedge.reversed
        };
        let checked = curve_surface_agreement::verify_parameter_correspondence(
            &model.edges[coedge.edge].curve,
            &coedge.pcurve,
            &face.surface,
            &nodes,
            reverse_world,
            tolerance_mm,
            budget,
        )?;
        (checked.status, checked.cells, None, None)
    } else {
        let checked = curve_surface_agreement::verify(
            &model.edges[coedge.edge].curve,
            &coedge.pcurve,
            &face.surface,
            coedge.reversed,
            tolerance_mm,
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
    verify_authored_use_at_tolerance(model, face, wire, slot, model.tolerance_mm, budget)
}

/// Check the declared parameter intervals of one incident edge use.
pub fn verify_edge_use_at_tolerance(
    model: &Model,
    face: usize,
    wire: usize,
    slot: usize,
    tolerance_mm: f64,
    budget: usize,
) -> Result<(Status, usize)> {
    model.validate_boundary_diagnostic_inputs()?;
    let source_face = model.faces.get(face).ok_or_else(|| Error::new("BREP_USE_INDEX", "Unknown face"))?;
    if wire != source_face.outer && !source_face.holes.contains(&wire) {
        return Err(Error::new("BREP_USE_INDEX", "Wire does not belong to face"));
    }
    if model.loops[wire].coedges.get(slot).is_none() {
        return Err(Error::new("BREP_USE_INDEX", "Unknown coedge"));
    }
    verify_authored_use_at_tolerance(model, face, wire, slot, tolerance_mm, budget)
}

pub(crate) fn verify_authored_use_at_tolerance(
    model: &Model,
    face: usize,
    wire: usize,
    slot: usize,
    tolerance_mm: f64,
    budget: usize,
) -> Result<(Status, usize)> {
    let face = &model.faces[face];
    let coedge = &model.loops[wire].coedges[slot];
    let nodes = trim_nodes(model, face, coedge)?;
    let checked = check_use(model, face, coedge, nodes, tolerance_mm, budget)?;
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
    /// None when no whole-curve result was obtained, including an exact point refutation.
    pub decision: Option<cad_predicates::BezierIdentityDecision>,
    /// Point-only diagnostic. Equality here never grants whole-edge identity.
    pub point_witness: Option<ExactPointWitness>,
}
#[derive(Clone, Debug)]
pub struct TrimmedJoinIssue {
    pub face: usize,
    pub wire: usize,
    pub edges: [usize; 2],
    pub vertex: usize,
    pub uv_parameters: [f64; 2],
    /// False indicates an exact mismatch. None indicates insufficient evidence.
    pub equal: Option<bool>,
}

#[derive(Clone, Debug)]
pub struct ExactReport {
    pub all_equal: bool,
    /// Endpoint closure alone does not establish simple trim regions.
    pub joins: Vec<(usize, usize, Option<bool>)>,
    pub all_joins_exact: bool,
    pub trimmed_join_issues: Vec<TrimmedJoinIssue>,
    pub work: u64,
    pub uses: Vec<ExactUse>,
}
impl ExactReport {
    /// A whole-curve or point-only exact difference refutes complete identity.
    /// Its absence does not prove equality on any unvisited interval.
    pub fn has_exact_counterexample(&self) -> bool {
        self.uses.iter().any(|u| {
            u.decision.as_ref().is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Different)
                || u.point_witness.as_ref().is_some_and(|w| w.result.point_equality == cad_predicates::BezierIdentity::Different)
        })
    }
}
/// Exact edge/lift identity on each requested use (explicit trims cover only
/// their declared intervals). Distinct from tolerance agreement. This alone is
/// not a certificate of valid trim regions, embedding or solid volume.
pub fn verify_exact(model: &Model, max_work: u64) -> Result<ExactReport> {
    model.validate_boundary_diagnostic_inputs()?;
    verify_exact_validated(model, max_work)
}

/// Exact boundary diagnostics for topology with declared active intervals.
pub fn verify_exact_active_edges(model: &Model, max_work: u64) -> Result<ExactReport> {
    model.validate_active_edge_geometry()?;
    verify_exact_validated(model, max_work)
}

fn verify_exact_validated(model: &Model, max_work: u64) -> Result<ExactReport> {
    if max_work == 0 || max_work > cad_predicates::MAX_WORK {
        return Err(Error::new("BREP_AGREEMENT_BUDGET","Exact boundary work must be in 1..1000000"));
    }
    let total_wires: usize = model.faces.iter().map(|f| 1 + f.holes.len()).sum();
    let total_coedges: usize = model
        .faces
        .iter()
        .flat_map(|f| std::iter::once(&f.outer).chain(&f.holes))
        .map(|&w| model.loops[w].coedges.len())
        .sum();
    let mut report=ExactReport{all_equal:true,joins:Vec::with_capacity(total_wires),all_joins_exact:true,trimmed_join_issues:Vec::new(),work:0,uses:Vec::with_capacity(total_coedges)};
    let mut curves = Vec::new();
    let mut jobs=Vec::new();
    for (face_id,face) in model.faces.iter().enumerate() {
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            curves.clear();
            curves.extend(model.loops[wire].coedges.iter().map(|c|c.pcurve.clone()));
            let coedges=&model.loops[wire].coedges;
            let ranges = coedges
                .iter()
                .map(|c| c.trim().map_or_else(|| c.pcurve.domain(), |t| t.pcurve_parameter))
                .collect::<Vec<_>>();
            // The authored lift describes the endpoint's sheet. Literal joins
            // in the same chart need no periodic equivalence proof.
            let closed = if curves.iter().zip(&ranges).all(|(c, r)| c.domain() == *r) {
                nurbs_core::trim_domain::exact_loop_joins(&curves)?
            } else {
                let joins = nurbs_core::trim_domain::exact_trimmed_loop_joins(
                    &curves, &ranges, max_work - report.work,
                )?;
                report.work += joins.work_used;
                for (i, equal) in joins.joins.into_iter().enumerate() {
                    if equal == Some(true) {
                        continue;
                    }
                    let next = (i + 1) % coedges.len();
                    let incoming = &coedges[i];
                    report.trimmed_join_issues.push(TrimmedJoinIssue {
                        face: face_id,
                        wire,
                        edges: [incoming.edge, coedges[next].edge],
                        vertex: model.edges[incoming.edge].vertices[usize::from(!incoming.reversed)],
                        uv_parameters: [ranges[i][1], ranges[next][0]],
                        equal,
                    });
                }
                joins.closed
            };
            report.all_joins_exact &= closed==Some(true);
            report.joins.push((face_id,wire,closed));
            for (coedge_id,coedge) in model.loops[wire].coedges.iter().enumerate() {
                jobs.push((report.uses.len(),face_id,coedge));
                report.uses.push(ExactUse{face:face_id,wire,coedge:coedge_id,edge:coedge.edge,decision:None,point_witness:None});
            }
        }
    }
    // Run simpler traversals first without dividing their proof budgets.
    // This preserves exact total-work admission and original output ordering.
    jobs.sort_by_key(|(_,face,c)| {
        let s=&model.faces[*face].surface;
        (c.edge_interval().is_some(), c.pcurve.degree!=1,s.degree_u+s.degree_v+c.pcurve.degree+model.edges[c.edge].curve.degree)
    });
    for (index,face,coedge) in jobs {
        let curve = &model.edges[coedge.edge].curve;
        let surface = &model.faces[face].surface;
        // On a bilinear support an authored world curve often literally copies
        // the trim's two coordinates. Let the full trace verifier check that
        // inexpensive case before spending the shared budget on a point probe.
        // This scheduling hint does not establish agreement.
        let copied_coordinates = surface.degree_u == 1 && surface.degree_v == 1
            && curve.control_points.len() == coedge.pcurve.control_points.len()
            && [[0,1],[1,0],[0,2],[2,0],[1,2],[2,1]].into_iter().any(|[a,b]| {
                coedge.pcurve.control_points.iter().enumerate().all(|(i,uv)| {
                    let j = if coedge.reversed {curve.control_points.len()-1-i} else {i};
                    curve.control_points[j][a] == uv[0] && curve.control_points[j][b] == uv[1]
                })
            });
        // A single biquadratic patch and quadratic trim admit a small complete
        // composition. Prefer its whole-curve decision on curved supports.
        let quadratic_composition = surface.degree_u == 2 && surface.degree_v == 2
            && surface.control_points.len() == 3 && surface.control_points[0].len() == 3
            && curve.control_points.len() == 3 && coedge.pcurve.control_points.len() == 3
            && curve.degree == 2 && coedge.pcurve.degree == 2;
        if !quadratic_composition && !copied_coordinates && coedge.trim().is_none() && curve.degree > 1 && coedge.pcurve.degree > 1 && report.work < max_work {
            // Refute nonlinear compositions at one exact station before attempting
            // coefficient expansion. A matching station grants no authority.
            if let Some(result) = curve_surface_agreement::verify_exact_point(
                curve, &coedge.pcurve, surface, coedge.reversed, 0.5, max_work - report.work,
            )? {
                report.work += result.work_used;
                if result.point_equality == cad_predicates::BezierIdentity::Different {
                    report.uses[index].point_witness = Some(ExactPointWitness {
                        normalized_parameter: 0.5,
                        result,
                    });
                    report.all_equal = false;
                    continue;
                }
            }
        }
        let decision=if report.work<max_work {
            if let Some(trim)=coedge.trim() {
                trim_nodes(model,&model.faces[face],coedge)?;
                let curve = &model.edges[coedge.edge].curve;
                let surface = &model.faces[face].surface;
                if trim.periodic_lift != [[0; 2]; 2]
                    && trim.curve_parameter == curve.domain()
                    && trim.pcurve_parameter == coedge.pcurve.domain()
                {
                    curve_surface_agreement::verify_exact(
                        curve, &coedge.pcurve, surface, coedge.reversed, max_work - report.work,
                    )?
                } else {
                    let (range, reverse_world) = if let Some(mut active) = coedge.edge_interval() {
                        if coedge.reversed {
                            active.reverse();
                        }
                        (active, false)
                    } else {
                        (trim.curve_parameter, coedge.reversed)
                    };
                    curve_surface_agreement::verify_exact_trimmed(
                        curve, &coedge.pcurve, surface, reverse_world,
                        range, trim.pcurve_parameter, max_work - report.work,
                    )?
                }
            }else{
                curve_surface_agreement::verify_exact(&model.edges[coedge.edge].curve,&coedge.pcurve,&model.faces[face].surface,coedge.reversed,max_work-report.work)?
            }
        }else{None};
        if let Some(d)=&decision{report.work+=d.work_used;}
        if decision.is_none() && coedge.trim().is_none() && report.work<max_work {
            let witness=curve_surface_agreement::verify_exact_point(
                &model.edges[coedge.edge].curve,&coedge.pcurve,&model.faces[face].surface,
                coedge.reversed,0.5,max_work-report.work)?;
            if let Some(w)=&witness {report.work+=w.work_used;}
            report.uses[index].point_witness=witness.map(|result|ExactPointWitness{normalized_parameter:0.5,result});
        }
        report.all_equal &=decision.as_ref().is_some_and(|d|d.outcome==cad_predicates::BezierIdentity::Equal);
        report.uses[index].decision=decision;
    }
    Ok(report)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moving_hollow_tensor_sides_fit_shared_exact_work_budget() {
        let ring = |radius: f64, z: f64, f: f64| {
            let h = f.hypot(1.);
            [
                [[radius, 0.], [radius, radius], [0., radius]],
                [[0., radius], [-radius, radius], [-radius, 0.]],
                [[-radius, 0.], [-radius, -radius], [0., -radius]],
                [[0., -radius], [radius, -radius], [radius, 0.]],
            ]
            .into_iter()
            .map(|points| nurbs_core::curve::Curve {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
                control_points: points
                    .into_iter()
                    .map(|xy| vec![2. * xy[0], xy[1] / h, z - xy[1] * f / h])
                    .collect(),
                weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
                periodic: false,
            })
            .collect::<Vec<_>>()
        };
        let mut sections = (0..=8)
            .map(|i| {
                let f = i as f64 / 8.;
                let outer = ring(0.5, 10. * f, f);
                let hole = ring(0.25, 10. * f, f)
                    .into_iter()
                    .rev()
                    .map(|c| c.reverse().unwrap())
                    .collect();
                vec![outer, hole]
            })
            .collect::<Vec<_>>();
        for (index, z) in [(0, 0.), (8, 10.)] {
            let flat = sections[index]
                .iter()
                .flatten()
                .cloned()
                .collect::<Vec<_>>();
            let projected = nurbs_core::section_projection::project(
                &flat,
                2,
                [0., 0.],
                z,
                2_f64.powi(-40),
                0.6,
                1000000,
            )
            .unwrap()
            .curves
            .unwrap();
            sections[index] = vec![projected[..4].to_vec(), projected[4..].to_vec()];
        }
        let model = crate::rational_section_loft(&sections).unwrap();
        assert_eq!(model.faces.len(), 66);
        let report = verify_exact(&model, 1000000).unwrap();
        assert!(
            report.all_equal && report.all_joins_exact,
            "work={} unresolved={:?}",
            report.work,
            report
                .uses
                .iter()
                .filter(|u| !u
                    .decision
                    .as_ref()
                    .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal))
                .collect::<Vec<_>>()
        );
        assert!(report.work < 1000000);
        let partial = verify_exact(&model, report.work - 1).unwrap();
        assert!(!partial.all_equal && partial.work <= report.work - 1);
        assert_eq!(partial.uses.len(), report.uses.len());
    }
    #[test]
    fn exact_closure_survives_a_nonplanar_bilinear_warp_and_weight_scaling() {
        let mut m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        // z -> z + xy/4: top/bottom become bilinear graphs. Every box edge
        // has constant x or y, so its exact image remains a straight segment.
        for v in &mut m.vertices {
            v.point[2] += v.point[0] * v.point[1] / 4.;
        }
        for e in &mut m.edges {
            for p in &mut e.curve.control_points {
                p[2] += p[0] * p[1] / 4.;
            }
            for w in &mut e.curve.weights {
                *w *= 3.;
            }
        }
        for f in &mut m.faces {
            for row in &mut f.surface.control_points {
                for p in row {
                    p[2] += p[0] * p[1] / 4.;
                }
            }
            for row in &mut f.surface.weights {
                for w in row {
                    *w *= 2.;
                }
            }
        }
        m.validate().unwrap();
        let r = verify_exact(&m, 1000000).unwrap();
        assert!(r.all_equal);
        assert!(r.all_joins_exact);
        assert_eq!(r.joins.len(), 6);
        assert_eq!(r.uses.len(), 24);
        let needed = r.work;
        assert!(needed > 0 && needed < 1000000);
        assert!(verify_exact(&m, needed).unwrap().all_equal);
        let partial = verify_exact(&m, needed - 1).unwrap();
        assert!(!partial.all_equal);
        assert!(partial.work <= needed - 1);
        assert_eq!(partial.uses.len(), 24);
    }
    #[test]
    fn exact_closure_distinguishes_a_subtolerance_gap_and_keeps_every_use() {
        let mut m = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let r = verify_exact(&m, 1000000).unwrap();
        assert!(r.all_equal);
        assert!(r.all_joins_exact);
        assert_eq!(r.joins.len(), 6);
        assert_eq!(r.uses.len(), 24);
        assert!(r.work <= 1000000);
        let partial = verify_exact(&m, 1).unwrap();
        assert!(!partial.all_equal);
        assert_eq!(partial.uses.len(), 24);
        assert!(partial.work <= 1);
        m.edges[0].curve.control_points[0][2] += 1e-12;
        assert!(verify(&m, 10000).unwrap().complete);
        let before = format!("{m:?}");
        let r = verify_exact(&m, 1000000).unwrap();
        assert!(!r.all_equal);
        assert!(r.uses.iter().any(|u| {
            u.decision
                .as_ref()
                .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Different)
        }));
        assert_eq!(format!("{m:?}"), before);
    }
    #[test]
    fn exhaustion_preserves_all_boundary_uses_without_mutation() {
        let model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let before = format!("{model:?}");
        let result = verify(&model, 1).unwrap();
        assert!(!result.complete);
        assert_eq!(result.cells, 1);
        assert_eq!(result.uses.len(), 24);
        assert_eq!(result.uses[0].status, Status::WithinTolerance);
        assert!(
            result.uses[1..]
                .iter()
                .all(|u| u.status == Status::Unresolved)
        );
        assert_eq!(format!("{model:?}"), before);
    }
    #[test]
    fn cylinder_and_sphere_boundary_charts_at_model_tolerance() {
        for model in [crate::cylinder(2., 3.).unwrap(), crate::sphere(2.).unwrap()] {
            let report = verify(&model, 4096).unwrap();
            assert!(report.complete);
            assert_eq!(report.uses.len(), 24);
            assert!(
                report
                    .uses
                    .iter()
                    .all(|u| u.status == Status::WithinTolerance)
            );
        }
    }
    #[test]
    fn lifted_periodic_uv_uses_the_same_wrap_in_validation_and_diagnostics() {
        let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let face = &mut model.faces[0];
        face.surface
            .control_points
            .push(face.surface.control_points[0].clone());
        face.surface.weights.push(face.surface.weights[0].clone());
        face.surface.knots_u = vec![-1., 0., 1., 2., 3.];
        face.surface.periodic_u = true;
        let wire = face.outer;
        for coedge in &mut model.loops[wire].coedges {
            for uv in &mut coedge.pcurve.control_points {
                uv[0] += 2.;
            }
        }
        let before = format!("{model:?}");
        assert!(model.validate().is_ok());
        let result = verify(&model, 10_000).unwrap();
        assert!(result.complete);
        assert_eq!(result.uses.len(), 24);
        assert!(model.validate().is_ok());
        assert_eq!(format!("{model:?}"), before);
        // A literal whole-period lift is valid. A fractional shift changes
        // the represented boundary and must still fail both validators.
        let mut displaced = model.clone();
        for coedge in &mut displaced.loops[wire].coedges {
            for uv in &mut coedge.pcurve.control_points { uv[0] += 0.25; }
        }
        assert!(displaced.validate().is_err());
        assert!(!verify(&displaced, 10_000).unwrap().complete);
    }
    #[test]
    fn sampled_mismatch_gets_a_local_diagnostic_and_bad_indices_still_refuse() {
        let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        for row in &mut model.faces[0].surface.control_points {
            for cp in row {
                cp[2] += 0.125;
            }
        }
        assert!(model.validate().is_err());
        let result = verify(&model, 10_000).unwrap();
        assert!(!result.complete);
        let bad: Vec<_> = result
            .uses
            .iter()
            .filter(|u| u.status == Status::Mismatch)
            .collect();
        assert_eq!(bad.len(), 4);
        assert!(
            bad.iter()
                .all(|u| u.face == 0 && u.witness_distance.unwrap()[0] > model.tolerance_mm)
        );
        model.loops[0].coedges[0].edge = usize::MAX;
        assert!(verify(&model, 10_000).is_err());
    }
    #[test]
    fn every_cube_boundary_use_can_be_proven() {
        let model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let result = verify(&model, 24).unwrap();
        assert!(result.complete);
        assert_eq!(result.uses.len(), 24);
        assert_eq!(result.cells, 24);
        assert!(
            result
                .uses
                .iter()
                .all(|u| u.status == Status::WithinTolerance)
        );
    }

    #[test]
    fn partial_annular_ruled_support_closes_every_authored_boundary_exactly() {
        let model =
            crate::circular_blend::partial_annular_quarter(20., 5., 6., 1.25, 1., 1e-7).unwrap();
        let before = format!("{model:?}");
        let r = verify_exact(&model, 1_000_000).unwrap();
        assert!(r.all_equal && r.all_joins_exact);
        assert_eq!(r.uses.len(), 108);
        assert!(r.work <= 1_000_000);
        assert!(r.uses.iter().all(|u| {
            u.decision
                .as_ref()
                .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Equal)
        }));
        assert_eq!(format!("{model:?}"), before);
    }
    #[test]
    fn partial_annular_exact_boundaries_cover_scale_radius_and_direction_matrix() {
        for scale in [0.1, 1., 10.] {
            for radius in [0.5, 1.25, 2.] {
                for direction in [-1., 1.] {
                    let model = crate::circular_blend::partial_annular_quarter(
                        20. * scale,
                        5. * scale,
                        6. * scale,
                        radius * scale,
                        direction,
                        1e-7 * scale,
                    )
                    .unwrap();
                    let r = verify_exact(&model, 1_000_000).unwrap();
                    assert!(
                        r.all_equal && r.all_joins_exact,
                        "scale={scale} radius={radius} direction={direction}: {r:?}"
                    );
                    assert_eq!(r.uses.len(), 108);
                }
            }
        }
    }
    #[test]
    fn sphere_charts_have_global_perspective_injectivity() {
        for radius in [2., 3., 1e-5, 1e6] {
            let model = crate::sphere(radius).unwrap();
            let before = format!("{model:?}");
            for (index, face) in model.faces.iter().enumerate() {
                let basis = [[1., 0., 0., 0.], [0., 1., 0., 0.]];
                let denominator = [0., 0., if index < 4 { 1. } else { -1. }, radius];
                let q = nurbs_core::surface_injectivity::certify_projective_projection(
                    &face.surface,
                    basis,
                    denominator,
                    16,
                )
                .unwrap();
                assert!(q.is_some(), "radius={radius}, face={index}, q={q:?}");
                assert!(
                    nurbs_core::surface_injectivity::certify_projective_projection(
                        &face.surface,
                        basis,
                        denominator,
                        15
                    )
                    .unwrap()
                    .is_none()
                );
            }
            assert_eq!(format!("{model:?}"), before);
        }
    }
    #[test]
    fn sphere_equator_uses_exact_rational_circle_traversal() {
        // Radius 3 makes the stereographic control coordinates binary-exact,
        // separating circle parameterization from control-coordinate rounding.
        let model = crate::sphere(3.).unwrap();
        let before = format!("{model:?}");
        let r = verify_exact(&model, 1000000).unwrap();
        assert!(r.all_equal, "{:?}", r.uses);
        assert!(r.all_joins_exact);
        assert_eq!(format!("{model:?}"), before);
        // Radius 2 still requires nonbinary 4/3 surface coordinates. A
        // tolerance-qualified sphere must not acquire an exact volume claim.
        let rounded = crate::sphere(2.).unwrap();
        assert!(verify(&rounded, 4096).unwrap().complete);
        let r = verify_exact(&rounded, 1000000).unwrap();
        assert!(!r.all_equal);
        assert!(r.uses.iter().any(|u| {
            u.decision
                .as_ref()
                .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Different)
        }));
    }
}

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
    verify_with_exact_impl(model, max_cells, max_work, false)
}

/// Whole-shell agreement with physical intervals on owned world carriers.
pub(crate) fn verify_with_exact_active_edges(
    model: &Model,
    max_cells: usize,
    max_work: u64,
) -> Result<QualifiedReport> {
    verify_with_exact_impl(model, max_cells, max_work, true)
}

fn verify_with_exact_impl(
    model: &Model,
    max_cells: usize,
    max_work: u64,
    active_edges: bool,
) -> Result<QualifiedReport> {
    if !(1..=1000000).contains(&max_cells) {
        return Err(Error::new(
            "BREP_AGREEMENT_BUDGET",
            "Boundary agreement budget must be in 1..1000000",
        ));
    }
    let exact = if active_edges {
        model.validate_active_boundary_diagnostic_inputs()?;
        verify_exact_validated(model, max_work)?
    } else {
        verify_exact(model, max_work)?
    };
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
        let c = &model.loops[u.wire].coedges[u.coedge];
        let face = &model.faces[u.face];
        let active = active_edges && c.edge_interval().is_some();
        let covers_edge = !active_edges || active || c.trim().is_none_or(|trim| {
            trim.curve_parameter == model.edges[c.edge].curve.domain()
                && trim.pcurve_parameter == c.pcurve.domain()
        });
        if covers_edge && u.decision
            .as_ref()
            .is_some_and(|p| p.outcome == cad_predicates::BezierIdentity::Equal)
        {
            entry.status = Status::WithinTolerance;
        } else if agreement.cells < max_cells {
            let nodes = if active { trim_nodes(model, face, c)? } else { None };
            let (status, cells, witness, witness_distance) = check_use(
                model, face, c, nodes, model.tolerance_mm,
                (max_cells - agreement.cells).min(100000),
            )?;
            agreement.cells += cells;
            entry.status = status;
            entry.witness = witness;
            entry.witness_distance = witness_distance;
        }
        agreement.complete &= entry.status == Status::WithinTolerance;
        agreement.uses.push(entry);
    }
    Ok(QualifiedReport { exact, agreement })
}
