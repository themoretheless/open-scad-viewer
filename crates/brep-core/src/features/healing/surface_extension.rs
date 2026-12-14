//! Atomic surface-only seam healing by bounded analytic surface extension.
//!
//! Extend clamped tensor-product carriers to authored UV limits, preserving the
//! clocks, edges, vertices, pcurves and persistent identities. Bound physical
//! displacement on complete strips and require a continuous lift verdict even
//! on replay. No projection or sewing takes place.

use crate::Model;
use crate::defects::{DefectBudget, DefectKind, classify_defects};
use crate::healing_report::{
    HealingConversion, HealingGapSummary, HealingReport, HealingRun, HealingStageReport,
    HealingStatus, model_hash,
};
use nurbs_core::curve_extension::{Continuity, End};
use nurbs_core::editing::surface_extension::extend_surface_to_parameter;
use nurbs_core::surface::{Axis, Surface};
use nurbs_core::{Error, Result};

pub const EXTEND_BUDGET_EXCEEDED: &str = "BREP_EXTEND_BUDGET_EXCEEDED";
pub const EXTEND_CAP_EXCEEDED: &str = "BREP_EXTEND_CAP_EXCEEDED";
pub const EXTEND_UNSUPPORTED: &str = "BREP_EXTEND_UNSUPPORTED";
pub const EXTEND_UNSTABLE: &str = "BREP_EXTEND_UNSTABLE";
pub const EXTEND_ERROR_GREW: &str = "BREP_EXTEND_ERROR_GREW";
pub const EXTEND_RESIDUAL: &str = "BREP_EXTEND_RESIDUAL";
pub const EXTEND_MEASUREMENT: &str = "BREP_EXTEND_MEASUREMENT";
pub const EXTEND_VALIDATION: &str = "BREP_EXTEND_VALIDATION";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceExtensionBudget {
    pub defects: DefectBudget,
    pub sewing_tolerance_mm: f64,
    pub extension_cap_mm: f64,
    pub max_candidates: usize,
    /// Deterministic samples per coedge used for before/after max-error evidence.
    pub samples_per_use: usize,
}

#[derive(Clone, Copy)]
struct Candidate {
    face: usize,
    axis: Axis,
    end: End,
    target: f64,
}

struct Measurement {
    maximum_mm: f64,
    per_face_mm: Vec<f64>,
    outside: Vec<bool>,
}

fn fail(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(code, message)
}

fn domain(surface: &Surface, axis: Axis) -> [f64; 2] {
    match axis {
        Axis::U => [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ],
        Axis::V => [
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.control_points[0].len()],
        ],
    }
}

fn measure(model: &Model, samples: usize) -> Result<Measurement> {
    let mut outside = vec![false; model.faces.len()];
    let mut per_face_mm = vec![0_f64; model.faces.len()];
    for (face_index, face) in model.faces.iter().enumerate() {
        let domains = [
            domain(&face.surface, Axis::U),
            domain(&face.surface, Axis::V),
        ];
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            for coedge in &model.loops[wire].coedges {
                let edge = &model.edges[coedge.edge].curve;
                let edge_domain = edge.domain();
                let pcurve_domain = match coedge.trim() {
                    None => coedge.pcurve.domain(),
                    Some(trim)
                        if trim.curve_parameter == edge_domain
                            && trim.periodic_lift == [[0; 2]; 2] =>
                    {
                        trim.pcurve_parameter
                    }
                    Some(_) => {
                        return Err(fail(
                            EXTEND_UNSUPPORTED,
                            "Seam repair requires a full spatial edge without periodic lifts",
                        ));
                    }
                };
                for sample in 0..samples {
                    let fraction = sample as f64 / (samples - 1) as f64;
                    let edge_fraction = if coedge.reversed {
                        1. - fraction
                    } else {
                        fraction
                    };
                    let edge_parameter =
                        edge_domain[0] * (1. - edge_fraction) + edge_domain[1] * edge_fraction;
                    let pcurve_parameter =
                        pcurve_domain[0] * (1. - fraction) + pcurve_domain[1] * fraction;
                    let edge_point = edge
                        .evaluate(edge_parameter)
                        .map_err(|error| {
                            fail(
                                EXTEND_MEASUREMENT,
                                format!("Edge evaluation failed: {}", error.message),
                            )
                        })?
                        .point;
                    let uv = coedge
                        .pcurve
                        .evaluate(pcurve_parameter)
                        .map_err(|error| {
                            fail(
                                EXTEND_MEASUREMENT,
                                format!("Pcurve evaluation failed: {}", error.message),
                            )
                        })?
                        .point;
                    if uv.len() != 2 || uv.iter().any(|value| !value.is_finite()) {
                        return Err(fail(
                            EXTEND_MEASUREMENT,
                            "Surface seam requires finite 2D pcurves",
                        ));
                    }
                    let clamped: [f64; 2] = std::array::from_fn(|axis| {
                        uv[axis].clamp(domains[axis][0], domains[axis][1])
                    });
                    outside[face_index] |= clamped != uv.as_slice();
                    let surface_point = face
                        .surface
                        .evaluate(clamped[0], clamped[1])
                        .map_err(|error| {
                            fail(
                                EXTEND_MEASUREMENT,
                                format!("Surface evaluation failed: {}", error.message),
                            )
                        })?
                        .point;
                    let error = crate::distance(&edge_point, &surface_point);
                    if !error.is_finite() {
                        return Err(fail(EXTEND_MEASUREMENT, "Non-finite surface seam error"));
                    }
                    per_face_mm[face_index] = per_face_mm[face_index].max(error);
                }
            }
        }
    }
    Ok(Measurement {
        maximum_mm: per_face_mm.iter().copied().fold(0., f64::max),
        per_face_mm,
        outside,
    })
}

#[cfg(test)]
fn norm(vector: [f64; 3]) -> f64 {
    vector.into_iter().fold(0., f64::hypot)
}

fn candidates_for_face(model: &Model, face: usize) -> Result<Vec<Candidate>> {
    let surface = &model.faces[face].surface;
    let domains = [domain(surface, Axis::U), domain(surface, Axis::V)];
    let mut minimum = [f64::INFINITY; 2];
    let mut maximum = [f64::NEG_INFINITY; 2];
    for &wire in std::iter::once(&model.faces[face].outer).chain(&model.faces[face].holes) {
        for coedge in &model.loops[wire].coedges {
            let trimmed;
            let curve = if let Some(trim) = coedge.trim() {
                let [a, b] = trim.pcurve_parameter;
                trimmed = coedge
                    .pcurve
                    .trim(a.min(b), a.max(b))
                    .map_err(|e| fail(EXTEND_UNSUPPORTED, e.message))?;
                &trimmed
            } else {
                &coedge.pcurve
            };
            for point in &curve.control_points {
                if point.len() != 2 || point.iter().any(|value| !value.is_finite()) {
                    return Err(fail(
                        EXTEND_UNSUPPORTED,
                        "Surface extension requires finite 2D pcurves",
                    ));
                }
                for axis in 0..2 {
                    minimum[axis] = minimum[axis].min(point[axis]);
                    maximum[axis] = maximum[axis].max(point[axis]);
                }
            }
        }
    }
    let mut requests = Vec::new();
    for (axis_index, axis) in [Axis::U, Axis::V].into_iter().enumerate() {
        if minimum[axis_index] < domains[axis_index][0] {
            requests.push(Candidate {
                face,
                axis,
                end: End::Start,
                target: minimum[axis_index],
            });
        }
        if maximum[axis_index] > domains[axis_index][1] {
            requests.push(Candidate {
                face,
                axis,
                end: End::Stop,
                target: maximum[axis_index],
            });
        }
    }
    if requests.is_empty() {
        return Err(fail(
            EXTEND_UNSUPPORTED,
            "Seam mismatch is not caused by a missing UV domain",
        ));
    }
    Ok(requests)
}

/// The displacement of every fixed-parameter path is at most the strip
/// width times the supremum of the tangent norm. Accumulate an outward bound.
fn strip_length(
    surface: &Surface,
    candidate: Candidate,
    joint: f64,
    cells: &mut usize,
) -> Result<f64> {
    let axis = usize::from(matches!(candidate.axis, Axis::V));
    let mut rectangle = [domain(surface, Axis::U), domain(surface, Axis::V)];
    rectangle[axis] = [candidate.target.min(joint), candidate.target.max(joint)];
    if *cells == 0 {
        return Err(fail(
            EXTEND_BUDGET_EXCEEDED,
            "No spans left for the extension bound",
        ));
    }
    let (bounds, work) = nurbs_core::normal_alignment::derivative_path_bounds(
        surface,
        rectangle,
        axis,
        (*cells).min(100_000),
    )
    .map_err(|e| fail(EXTEND_UNSUPPORTED, e.message))?;
    *cells -= work;
    let bounds = bounds.ok_or_else(|| {
        fail(
            EXTEND_BUDGET_EXCEEDED,
            "Could not enclose every derivative span of the extension",
        )
    })?;
    let squared = bounds
        .components()
        .into_iter()
        .fold(0_f64, |sum, [lo, hi]| {
            let v = lo.abs().max(hi.abs());
            (sum + (v * v).next_up()).next_up()
        });
    let upper = (squared.sqrt().next_up() * (candidate.target - joint).abs().next_up()).next_up();
    if !upper.is_finite() {
        return Err(fail(EXTEND_UNSUPPORTED, "Unbounded extension displacement"));
    }
    Ok(upper)
}

fn extend_face(
    model: &mut Model,
    requests: &[Candidate],
    budget: SurfaceExtensionBudget,
    cells: &mut usize,
) -> Result<HealingConversion> {
    let face = requests[0].face;
    let surface = &mut model.faces[face].surface;
    let affine =
        nurbs_core::surface_injectivity::certify_affine_parameterization(surface).is_some();
    let mut lengths = [0_f64; 2];
    for &request in requests {
        let joint = domain(surface, request.axis)[usize::from(request.end == End::Stop)];
        let extension = extend_surface_to_parameter(
            surface,
            request.axis,
            request.end,
            request.target,
            Continuity::C2,
        )
        .map_err(|e| {
            fail(
                EXTEND_UNSUPPORTED,
                format!("Surface extension failed: {}", e.message),
            )
        })?;
        if !extension.stable {
            return Err(fail(
                EXTEND_UNSTABLE,
                format!(
                    "Extrapolation growth {} exceeds the stability limit",
                    extension.max_extrapolation_growth
                ),
            ));
        }
        let length = strip_length(&extension.surface, request, joint, cells)?;
        let axis = usize::from(matches!(request.axis, Axis::V));
        lengths[axis] = lengths[axis].max(length);
        *surface = extension.surface;
    }
    // A corner may require both translations. Opposite strips on one axis
    // cannot both belong to a path starting in the original rectangle.
    let upper = (lengths[0] + lengths[1]).next_up();
    if upper > budget.extension_cap_mm {
        return Err(fail(
            EXTEND_CAP_EXCEEDED,
            format!(
                "Extension bound {upper} mm exceeds cap {} mm",
                budget.extension_cap_mm
            ),
        ));
    }
    if *cells == 0 {
        return Err(fail(
            EXTEND_BUDGET_EXCEEDED,
            "Extension chart proof has no remaining spans",
        ));
    }
    let proof = nurbs_core::surface_injectivity::certify_chart(surface, (*cells).min(100_000))
        .map_err(|e| fail(EXTEND_UNSUPPORTED, e.message))?;
    *cells = cells.saturating_sub(proof.spans);
    if !proof.proven {
        let code = if proof.reason == "work-limit" {
            EXTEND_BUDGET_EXCEEDED
        } else {
            EXTEND_UNSUPPORTED
        };
        return Err(fail(code, "Extended chart injectivity is unresolved"));
    }
    Ok(HealingConversion {
        entity_id: model.1.faces[face],
        from: if affine {
            "affinePlane"
        } else {
            "nurbsSurface"
        }
        .into(),
        to: if affine {
            "extendedAffinePlane"
        } else {
            "extendedNurbsSurface"
        }
        .into(),
        rationale: format!(
            "Continued {} clamped UV boundaries, displacement bounded by {upper} mm",
            requests.len()
        ),
    })
}

fn metric(stage: &str, fixed: usize) -> HealingStageReport {
    HealingStageReport {
        stage: stage.into(),
        fixed,
        skipped: 0,
        remaining: 0,
        skipped_details: Vec::new(),
    }
}

/// Extend eligible surfaces without moving edge or vertex geometry. Any typed
/// error discards the private staged model and returns no partial repair.
pub fn extend_surface_seams(model: &Model, budget: SurfaceExtensionBudget) -> Result<HealingRun> {
    if !budget.sewing_tolerance_mm.is_finite()
        || budget.sewing_tolerance_mm <= 0.
        || !budget.extension_cap_mm.is_finite()
        || budget.extension_cap_mm <= 0.
        || budget.extension_cap_mm > budget.sewing_tolerance_mm
        || !(1..=1_000_000).contains(&budget.defects.max_cells)
        || budget.max_candidates == 0
        || budget.max_candidates > 4096
        || !(8..=256).contains(&budget.samples_per_use)
    {
        return Err(fail(
            EXTEND_BUDGET_EXCEEDED,
            "Require 0 < extension cap <= sewing tolerance, 1..4096 candidates and 8..256 samples",
        ));
    }
    model
        .validate_boundary_diagnostic_inputs()
        .map_err(|error| {
            fail(
                EXTEND_VALIDATION,
                format!("Invalid seam diagnostic input: {}", error.message),
            )
        })?;
    let before = measure(model, budget.samples_per_use)?;
    let mut candidates = Vec::new();
    let mut count = 0;
    for (face, &error) in before.per_face_mm.iter().enumerate() {
        if before.outside[face] || error > model.tolerance_mm {
            let requests = candidates_for_face(model, face)?;
            count += requests.len();
            if count > budget.max_candidates {
                return Err(fail(
                    EXTEND_BUDGET_EXCEEDED,
                    "UV boundary count exceeds candidate budget",
                ));
            }
            candidates.push(requests);
        }
    }
    let mut staged = model.clone();
    let mut conversions = Vec::with_capacity(candidates.len());
    let mut cells = budget.defects.max_cells;
    for requests in candidates {
        conversions.push(extend_face(&mut staged, &requests, budget, &mut cells)?);
    }
    let extended = conversions.len();
    let after = if extended == 0 {
        &before
    } else {
        &measure(&staged, budget.samples_per_use)?
    };
    let after_mm = after.maximum_mm;
    if after_mm > before.maximum_mm.max(model.tolerance_mm) {
        return Err(fail(
            EXTEND_ERROR_GREW,
            format!(
                "Maximum seam error grew from {} to {after_mm} mm",
                before.maximum_mm
            ),
        ));
    }
    if after_mm > model.tolerance_mm || after.outside.contains(&true) {
        return Err(fail(
            EXTEND_RESIDUAL,
            "Extended surface still misses an authored pcurve",
        ));
    }
    staged
        .validate()
        .map_err(|e| fail(EXTEND_VALIDATION, e.message))?;
    if cells == 0 {
        return Err(fail(
            EXTEND_BUDGET_EXCEEDED,
            "No remaining budget for full-interval agreement",
        ));
    }
    let residual = classify_defects(
        &staged,
        DefectBudget {
            max_cells: cells,
            ..budget.defects
        },
    )?;
    if residual
        .defects
        .iter()
        .any(|d| d.kind == DefectKind::BadPCurve)
    {
        return Err(fail(
            EXTEND_RESIDUAL,
            "Full-interval BadPCurve evidence remains after extension",
        ));
    }
    if !residual.complete {
        return Err(fail(
            EXTEND_BUDGET_EXCEEDED,
            "Full-interval agreement is unresolved",
        ));
    }
    let report = HealingReport {
        input_hash: model_hash(model),
        output_hash: model_hash(&staged),
        status: HealingStatus::Complete,
        operations: Vec::new(),
        gaps: HealingGapSummary {
            before_mm: before.maximum_mm,
            after_mm,
        },
        sewn_edges: Vec::new(),
        conversions,
        displacement: Vec::new(),
        certificates: Vec::new(),
        displacement_budget_mm: budget.extension_cap_mm,
        cumulative_displacement_mm: 0.,
        unresolved_defects: Vec::new(),
        refusal_reasons: Vec::new(),
        tolerance_unification: None,
        stages: vec![
            metric("surfaceExtension", extended),
            metric("project", 0),
            metric("stitch", 0),
        ],
    };
    report.validate()?;
    Ok(HealingRun {
        model: staged,
        report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::healing_report::HEALING_REPORT_VERSION;

    fn budget(model: &Model, cap: f64) -> SurfaceExtensionBudget {
        SurfaceExtensionBudget {
            defects: DefectBudget::default(),
            sewing_tolerance_mm: model.tolerance_mm * 4.,
            extension_cap_mm: model.tolerance_mm * cap,
            max_candidates: 8,
            samples_per_use: 33,
        }
    }

    fn trimmed_plane_model(gap: f64) -> Model {
        let mut model = crate::cuboid([0.; 3], [2.; 3]).unwrap();
        let surface = model.faces[0].surface.clone();
        let [u0, u1] = domain(&surface, Axis::U);
        let [_, v1] = domain(&surface, Axis::V);
        let speed = norm(
            surface
                .evaluate(u1, v1)
                .unwrap()
                .first_derivatives()
                .unwrap()
                .0,
        );
        model.faces[0].surface = surface
            .trim([u0, u1 - gap / speed, domain(&surface, Axis::V)[0], v1])
            .unwrap();
        model
    }

    fn stage<'a>(run: &'a HealingRun, name: &str) -> &'a HealingStageReport {
        run.report
            .stages
            .iter()
            .find(|stage| stage.stage == name)
            .unwrap()
    }

    #[test]
    fn geometric_extension_closes_gap_without_stitch_and_round_trips_report() {
        let model = trimmed_plane_model(2e-7);
        let ids = model.1.clone();
        let original_edges = model.edges.clone();
        let run = extend_surface_seams(&model, budget(&model, 4.)).unwrap();
        assert_eq!(stage(&run, "surfaceExtension").fixed, 1);
        assert_eq!(stage(&run, "project").fixed, 0);
        assert_eq!(stage(&run, "stitch").fixed, 0);
        assert!(run.report.sewn_edges.is_empty());
        assert_eq!(run.report.conversions.len(), 1);
        assert!(run.report.gaps.before_mm > model.tolerance_mm);
        assert!(run.report.gaps.after_mm <= model.tolerance_mm);
        assert!(run.report.gaps.after_mm < run.report.gaps.before_mm);
        assert_eq!(run.model.edges, original_edges);
        assert_eq!(run.model.1, ids);
        run.model.validate().unwrap();
        let end = domain(&run.model.faces[0].surface, Axis::U)[1];
        let point = run.model.faces[0].surface.evaluate(end, 0.5).unwrap().point;
        let reference = crate::cuboid([0.; 3], [2.; 3]).unwrap();
        let reference_end = domain(&reference.faces[0].surface, Axis::U)[1];
        let expected = reference.faces[0]
            .surface
            .evaluate(reference_end, 0.5)
            .unwrap()
            .point;
        for axis in 0..3 {
            assert!((point[axis] - expected[axis]).abs() <= model.tolerance_mm);
        }
        assert_eq!(HEALING_REPORT_VERSION, 3);
        let json = run.report.to_json().unwrap();
        assert_eq!(HealingReport::from_json(&json).unwrap(), run.report);
    }

    #[test]
    fn extension_above_cap_is_typed_and_atomic() {
        let model = trimmed_plane_model(2e-7);
        let error = extend_surface_seams(&model, budget(&model, 1.)).unwrap_err();
        assert_eq!(error.code, EXTEND_CAP_EXCEEDED);
        assert_eq!(model, trimmed_plane_model(2e-7));
    }

    #[test]
    fn unstable_extrapolation_rolls_back_with_typed_error() {
        let mut model = crate::cuboid([0.; 3], [2.; 3]).unwrap();
        let degree = 20;
        let surface = Surface {
            degree_u: degree,
            degree_v: 1,
            knots_u: [vec![0.; degree + 1], vec![1.; degree + 1]].concat(),
            knots_v: vec![0., 0., 1., 1.],
            control_points: (0..=degree)
                .map(|i| {
                    [0., 1.]
                        .map(|z| {
                            vec![
                                i as f64 / degree as f64,
                                if i % 2 == 0 { 0.5 } else { -0.5 },
                                z,
                            ]
                        })
                        .to_vec()
                })
                .collect(),
            weights: vec![vec![1.; 2]; degree + 1],
            periodic_u: false,
            periodic_v: false,
        };
        model.faces[0].surface = surface.trim([0., 1. - 1e-6, 0., 1.]).unwrap();
        let before = model.clone();
        let mut unsafe_budget = budget(&model, 1e9);
        unsafe_budget.sewing_tolerance_mm = model.tolerance_mm * 1e9;
        let error = extend_surface_seams(&model, unsafe_budget).unwrap_err();
        assert_eq!(error.code, EXTEND_UNSTABLE);
        assert_eq!(model, before);
    }

    #[test]
    fn extension_replay_is_a_bit_identical_no_op() {
        let model = trimmed_plane_model(2e-7);
        let run = extend_surface_seams(&model, budget(&model, 4.)).unwrap();
        let replay = extend_surface_seams(&run.model, budget(&model, 4.)).unwrap();
        assert_eq!(stage(&replay, "surfaceExtension").fixed, 0);
        assert_eq!(replay.model, run.model);
        assert_eq!(model_hash(&replay.model), model_hash(&run.model));
        assert!(replay.report.conversions.is_empty());
    }

    #[test]
    fn non_domain_surface_mismatch_is_unsupported_not_projected_or_stitched() {
        let mut model = crate::cuboid([0.; 3], [2.; 3]).unwrap();
        model.faces[0].surface =
            nurbs_core::patches::plane([0., 0., 10.], [2., 0., 0.], [0., 2., 0.]).unwrap();
        let before = model.clone();
        let error = extend_surface_seams(&model, budget(&model, 4.)).unwrap_err();
        assert_eq!(error.code, EXTEND_UNSUPPORTED);
        assert_eq!(model, before);
    }
}
