//! Atomic canonicalization of planar and rotational B-spline faces.
//!
//! Plane fits reproject the oriented 3D edges. Conical and cylindrical
//! reductions retain both native UV clocks, so existing trims stay attached.
//! Every changed wall must satisfy the distance, boundary and area budgets.
//! Edges, vertices, topology and persistent IDs stay untouched.

use crate::analysis::surface_classify::{
    SurfaceClass, SurfaceClassification, classify_surface, face_area,
};
use crate::healing_report::{
    HealingConversion, HealingGapSummary, HealingReport, HealingRun, HealingStageReport,
    HealingStageSkip, HealingStatus, model_hash,
};
use crate::{Coedge, Model};
use nurbs_core::analysis::analytic_recognition::{AnalyticPrimitive, certify_primitive};
use nurbs_core::analysis::ransac_primitives::{
    PrimitiveKind, PrimitiveParams, RansacOptions, detect_primitives,
};
use nurbs_core::curve_pullback;
use nurbs_core::editing::rotational_reduction::{self, RotationalReduction};
use nurbs_core::foundation::guards::Budget;
use nurbs_core::surface::Surface;
use nurbs_core::{Error, Result};

pub const CANONICAL_CAST_BUDGET: &str = "BREP_CANONICAL_CAST_BUDGET";
pub const CANONICAL_CAST_UNSUPPORTED: &str = "BREP_CANONICAL_CAST_UNSUPPORTED";
pub const CANONICAL_CAST_NO_FIT: &str = "BREP_CANONICAL_CAST_NO_FIT";
pub const CANONICAL_CAST_DEVIATION: &str = "BREP_CANONICAL_CAST_DEVIATION";
pub const CANONICAL_CAST_PROJECTION: &str = "BREP_CANONICAL_CAST_PROJECTION";
pub const CANONICAL_CAST_AREA_DELTA: &str = "BREP_CANONICAL_CAST_AREA_DELTA";
pub const CANONICAL_CAST_AREA_GREW: &str = "BREP_CANONICAL_CAST_AREA_GREW";
pub const CANONICAL_CAST_VALIDATION: &str = "BREP_CANONICAL_CAST_VALIDATION";
/// Stage-skip code for a freeform face certified (from its coefficients) to
/// lie on a cylinder or cone. The face geometry is left untouched; the
/// annotation carries the primitive parameters and the distance bound.
pub const CANONICAL_CAST_ANALYTIC_ANNOTATED: &str = "BREP_CANONICAL_CAST_ANALYTIC_ANNOTATED";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CanonicalCastBudget {
    /// Maximum plane control deviation or rotational displacement plus fit residual.
    pub tolerance_mm: f64,
    /// Maximum permitted absolute trimmed-face area change.
    pub area_delta_cap_mm2: f64,
    pub max_candidates: usize,
    pub ransac_iterations: usize,
    /// Per-pcurve continuous curve/surface agreement work limit.
    pub max_agreement_cells: usize,
    /// Shared classification and trimmed-area quadrature budget.
    pub work: Budget,
}

impl Default for CanonicalCastBudget {
    fn default() -> Self {
        Self {
            tolerance_mm: 1e-3,
            area_delta_cap_mm2: 1e-6,
            max_candidates: 64,
            ransac_iterations: 64,
            max_agreement_cells: 100_000,
            work: Budget {
                max_iterations: 20_000_000,
                ..Budget::default()
            },
        }
    }
}

fn fail(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(code, message)
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul(a: [f64; 3], scale: f64) -> [f64; 3] {
    [a[0] * scale, a[1] * scale, a[2] * scale]
}

fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let length = norm(a);
    (length.is_finite() && length > 1e-14).then(|| mul(a, 1. / length))
}

fn control_points(surface: &Surface) -> Result<Vec<[f64; 3]>> {
    let points = surface
        .control_points
        .iter()
        .flatten()
        .map(|point| {
            if point.len() != 3 || point.iter().any(|value| !value.is_finite()) {
                Err(fail(
                    CANONICAL_CAST_UNSUPPORTED,
                    "Canonical cast requires finite 3D surface control points",
                ))
            } else {
                Ok([point[0], point[1], point[2]])
            }
        })
        .collect::<Result<Vec<_>>>()?;
    if points.len() < 3 || points.len() > 65536 {
        return Err(fail(
            CANONICAL_CAST_BUDGET,
            "Plane fitting requires 3..=65536 control points",
        ));
    }
    Ok(points)
}

fn exact_affine_plane(surface: &Surface) -> bool {
    if surface.degree_u != 1
        || surface.degree_v != 1
        || surface.periodic_u
        || surface.periodic_v
        || surface.control_points.len() != 2
        || surface.control_points.iter().any(|row| row.len() != 2)
        || surface
            .control_points
            .iter()
            .flatten()
            .any(|point| point.len() != 3)
        || surface.weights.iter().flatten().any(|weight| *weight != 1.)
    {
        return false;
    }
    let cp = |i: usize, j: usize| {
        let p = &surface.control_points[i][j];
        [p[0], p[1], p[2]]
    };
    let origin = cp(0, 0);
    let du = sub(cp(1, 0), origin);
    let dv = sub(cp(0, 1), origin);
    let opposite = sub(cp(1, 1), origin);
    let closure = norm(sub(opposite, add(du, dv)));
    let scale = norm(du).max(norm(dv)).max(norm(opposite)).max(1.);
    norm(du) > 0. && norm(dv) > 0. && closure <= 1e-12 * scale
}

#[derive(Clone, Copy)]
struct PlaneFit {
    normal: [f64; 3],
    offset: f64,
    max_deviation_mm: f64,
}

fn fit_plane(surface: &Surface, budget: CanonicalCastBudget) -> Result<PlaneFit> {
    let points = control_points(surface)?;
    let options = RansacOptions {
        threshold: budget.tolerance_mm,
        min_inliers: points.len(),
        max_iterations: budget.ransac_iterations,
        max_primitives: 1,
        early_exit_fraction: 1.,
        seed: 0x814,
        detect_plane: true,
        detect_sphere: false,
        detect_cylinder: false,
        detect_cone: false,
    };
    let detected = detect_primitives(&points, None, &options).map_err(|error| {
        fail(
            CANONICAL_CAST_NO_FIT,
            format!("Best-fit plane detection failed: {}", error.message),
        )
    })?;
    let Some(candidate) = detected.first() else {
        return Err(fail(
            CANONICAL_CAST_DEVIATION,
            "No plane contains the complete control net within the requested tolerance",
        ));
    };
    if candidate.kind != PrimitiveKind::Plane || candidate.inlier_indices.len() != points.len() {
        return Err(fail(
            CANONICAL_CAST_DEVIATION,
            "The best-fit plane does not include every control point",
        ));
    }
    let PrimitiveParams::Plane { normal, offset } = candidate.params else {
        return Err(fail(
            CANONICAL_CAST_NO_FIT,
            "Plane detector returned another primitive",
        ));
    };
    let normal = unit(normal)
        .ok_or_else(|| fail(CANONICAL_CAST_NO_FIT, "Best-fit plane normal is degenerate"))?;
    let max_deviation_mm = points
        .iter()
        .map(|point| (dot(*point, normal) + offset).abs())
        .fold(0., f64::max);
    if !max_deviation_mm.is_finite() {
        return Err(fail(
            CANONICAL_CAST_NO_FIT,
            "Non-finite control-net deviation",
        ));
    }
    if max_deviation_mm >= budget.tolerance_mm {
        return Err(fail(
            CANONICAL_CAST_DEVIATION,
            format!(
                "Maximum control-net deviation {max_deviation_mm} mm is not strictly below {} mm",
                budget.tolerance_mm
            ),
        ));
    }
    Ok(PlaneFit {
        normal,
        offset,
        max_deviation_mm,
    })
}

fn source_normal(surface: &Surface) -> Option<[f64; 3]> {
    let u =
        (surface.knots_u[surface.degree_u] + surface.knots_u[surface.control_points.len()]) * 0.5;
    let v = (surface.knots_v[surface.degree_v] + surface.knots_v[surface.control_points[0].len()])
        * 0.5;
    let evaluation = surface.evaluate(u, v).ok()?;
    let (du, dv) = evaluation.first_derivatives()?;
    unit(cross(du, dv))
}

fn target_plane(model: &Model, face: usize, fit: PlaneFit, tolerance_mm: f64) -> Result<Surface> {
    let surface = &model.faces[face].surface;
    let points = control_points(surface)?;
    let centroid = points.iter().fold([0.; 3], |sum, point| {
        add(sum, mul(*point, 1. / points.len() as f64))
    });
    let mut normal = fit.normal;
    let mut offset = fit.offset;
    if source_normal(surface).is_some_and(|source| dot(source, normal) < 0.) {
        normal = mul(normal, -1.);
        offset = -offset;
    }
    let origin = sub(centroid, mul(normal, dot(centroid, normal) + offset));
    let u =
        (surface.knots_u[surface.degree_u] + surface.knots_u[surface.control_points.len()]) * 0.5;
    let v = (surface.knots_v[surface.degree_v] + surface.knots_v[surface.control_points[0].len()])
        * 0.5;
    let derivatives = surface
        .evaluate(u, v)
        .ok()
        .and_then(|evaluation| evaluation.first_derivatives().map(|(du, dv)| (du, dv)));
    let axis_u = derivatives
        .and_then(|(du, dv)| {
            unit(sub(du, mul(normal, dot(du, normal))))
                .or_else(|| unit(sub(dv, mul(normal, dot(dv, normal)))))
        })
        .or_else(|| {
            let seed = if normal[0].abs() < 0.9 {
                [1., 0., 0.]
            } else {
                [0., 1., 0.]
            };
            unit(cross(normal, seed))
        })
        .ok_or_else(|| fail(CANONICAL_CAST_NO_FIT, "Cannot construct a plane UV frame"))?;
    let axis_v = cross(normal, axis_u);

    let mut minimum = [f64::INFINITY; 2];
    let mut maximum = [f64::NEG_INFINITY; 2];
    for &wire in std::iter::once(&model.faces[face].outer).chain(&model.faces[face].holes) {
        for coedge in &model.loops[wire].coedges {
            for point in &model.edges[coedge.edge].curve.control_points {
                if point.len() != 3 || point.iter().any(|value| !value.is_finite()) {
                    return Err(fail(
                        CANONICAL_CAST_UNSUPPORTED,
                        "Canonical cast requires finite 3D edge control points",
                    ));
                }
                let delta = sub([point[0], point[1], point[2]], origin);
                let uv = [dot(delta, axis_u), dot(delta, axis_v)];
                for axis in 0..2 {
                    minimum[axis] = minimum[axis].min(uv[axis]);
                    maximum[axis] = maximum[axis].max(uv[axis]);
                }
            }
        }
    }
    let span = [maximum[0] - minimum[0], maximum[1] - minimum[1]];
    if span
        .iter()
        .any(|value| !value.is_finite() || *value <= 1e-12)
    {
        return Err(fail(
            CANONICAL_CAST_UNSUPPORTED,
            "Trim control hull has a degenerate planar extent",
        ));
    }
    let patch_origin = add(
        origin,
        add(
            mul(axis_u, minimum[0] - tolerance_mm),
            mul(axis_v, minimum[1] - tolerance_mm),
        ),
    );
    nurbs_core::patches::plane(
        patch_origin,
        mul(axis_u, span[0] + 2. * tolerance_mm),
        mul(axis_v, span[1] + 2. * tolerance_mm),
    )
    .map_err(|error| {
        fail(
            CANONICAL_CAST_NO_FIT,
            format!("Canonical plane construction failed: {}", error.message),
        )
    })
}

fn reproject_trims(
    model: &Model,
    face: usize,
    target: &Surface,
    budget: CanonicalCastBudget,
) -> Result<Vec<(usize, usize, Coedge)>> {
    let mut replacements = Vec::new();
    for &wire in std::iter::once(&model.faces[face].outer).chain(&model.faces[face].holes) {
        for (index, coedge) in model.loops[wire].coedges.iter().enumerate() {
            if coedge.trim().is_some() {
                return Err(fail(
                    CANONICAL_CAST_UNSUPPORTED,
                    "Subcurve coedge trims are outside the canonical-cast projection scope",
                ));
            }
            let edge = &model.edges[coedge.edge];
            let oriented = if coedge.reversed {
                edge.curve.reverse().map_err(|error| {
                    fail(
                        CANONICAL_CAST_PROJECTION,
                        format!("Edge reversal failed: {}", error.message),
                    )
                })?
            } else {
                edge.curve.clone()
            };
            let projection = curve_pullback::project(
                &oriented,
                target,
                curve_pullback::Limits {
                    tolerance: model.tolerance_mm,
                    max_segments: 256,
                    max_iterations: 32,
                    agreement_cells: budget.max_agreement_cells,
                },
            )
            .map_err(|error| {
                fail(
                    CANONICAL_CAST_PROJECTION,
                    format!("Pcurve projection failed: {}", error.message),
                )
            })?;
            if !projection.within_tolerance {
                return Err(fail(
                    CANONICAL_CAST_PROJECTION,
                    format!(
                        "Full-interval projection of edge {} was not certified",
                        coedge.edge
                    ),
                ));
            }
            let pcurve = projection.pcurve.ok_or_else(|| {
                fail(
                    CANONICAL_CAST_PROJECTION,
                    "Certified projection has no pcurve",
                )
            })?;
            replacements.push((
                wire,
                index,
                Coedge::new(coedge.edge, coedge.reversed, pcurve),
            ));
        }
    }
    Ok(replacements)
}

/// Turn a sampled cylinder/cone classification into exact primitive
/// parameters and certify the face carrier against them from its
/// coefficients. Cone apex/half-angle come from a least-squares line of
/// radial distance against axial height along the classified axis.
fn certify_rotational(
    surface: &Surface,
    class: &SurfaceClassification,
    tolerance_mm: f64,
) -> Result<Option<(AnalyticPrimitive, f64)>> {
    let Some(axis) = class.axis else {
        return Ok(None);
    };
    let primitive = match class.class {
        SurfaceClass::Cylinder => {
            let Some(radius) = class.radius else {
                return Ok(None);
            };
            AnalyticPrimitive::Cylinder {
                point: axis.point,
                axis: axis.direction,
                radius,
            }
        }
        SurfaceClass::Cone => {
            let mut e = axis.direction;
            let (p, q) = (surface.degree_u, surface.degree_v);
            let (n, m) = (
                surface.control_points.len(),
                surface.control_points[0].len(),
            );
            let (u0, u1) = (surface.knots_u[p], surface.knots_u[n]);
            let (v0, v1) = (surface.knots_v[q], surface.knots_v[m]);
            let mut rows = Vec::new();
            for i in 0..=8 {
                for j in 0..=8 {
                    let ev = surface.evaluate(
                        u0 + (u1 - u0) * i as f64 / 8.,
                        v0 + (v1 - v0) * j as f64 / 8.,
                    )?;
                    let d = sub([ev.point[0], ev.point[1], ev.point[2]], axis.point);
                    let h = dot(d, e);
                    rows.push((h, norm(sub(d, mul(e, h)))));
                }
            }
            let k = rows.len() as f64;
            let (sh, sr) = rows.iter().fold((0., 0.), |a, r| (a.0 + r.0, a.1 + r.1));
            let (mh, mr) = (sh / k, sr / k);
            let (sxy, sxx) = rows.iter().fold((0., 0.), |a, r| {
                (a.0 + (r.0 - mh) * (r.1 - mr), a.1 + (r.0 - mh).powi(2))
            });
            if !(sxx > 0.) {
                return Ok(None);
            }
            let mut slope = sxy / sxx;
            let apex_h = mh - mr / slope;
            if !slope.is_finite() || slope == 0. || !apex_h.is_finite() {
                return Ok(None);
            }
            let apex = add(axis.point, mul(e, apex_h));
            if slope < 0. {
                e = mul(e, -1.);
                slope = -slope;
            }
            AnalyticPrimitive::Cone {
                apex,
                axis: e,
                half_angle: slope.atan(),
            }
        }
        _ => return Ok(None),
    };
    let Ok(Some(bound)) = certify_primitive(surface, &primitive) else {
        return Ok(None);
    };
    Ok((bound <= tolerance_mm).then_some((primitive, bound)))
}

fn unsupported_rotational(class: SurfaceClass) -> Result<()> {
    if matches!(class, SurfaceClass::Cylinder | SurfaceClass::Cone) {
        Err(fail(
            CANONICAL_CAST_UNSUPPORTED,
            format!(
                "No certified fixed-trim reduction of the near-{class:?} face fits the distance budget"
            ),
        ))
    } else {
        Ok(())
    }
}

fn check_area_delta(before: f64, after: f64, cap: f64) -> Result<f64> {
    let delta = after - before;
    if !delta.is_finite() || !before.is_finite() || !after.is_finite() {
        return Err(fail(
            CANONICAL_CAST_AREA_DELTA,
            "Non-finite trimmed-face area",
        ));
    }
    if delta > cap {
        return Err(fail(
            CANONICAL_CAST_AREA_GREW,
            format!("Face area grew by {delta} mm^2, above cap {cap} mm^2; cast rolled back"),
        ));
    }
    if delta.abs() > cap {
        return Err(fail(
            CANONICAL_CAST_AREA_DELTA,
            format!(
                "Absolute face-area delta {} mm^2 exceeds cap {cap} mm^2; cast rolled back",
                delta.abs()
            ),
        ));
    }
    Ok(delta)
}

enum Cast {
    Plane(usize),
    Rotational(usize, Box<RotationalReduction>),
}

// Use the sampled classifier only for proposing plane fits and annotations.
// An interior perturbation can make a reducible wall classify as freeform.
fn rotational_candidate(
    surface: &Surface,
    budget: CanonicalCastBudget,
) -> Result<Option<RotationalReduction>> {
    if (surface.degree_u < 2 || surface.control_points[0].len() <= 2)
        && (surface.degree_v < 2 || surface.control_points.len() <= 2)
    {
        return Ok(None);
    }
    let fit = match rotational_reduction::reduce_revolved_surface(
        surface,
        budget.tolerance_mm,
        budget.tolerance_mm.min(1e-7),
        &budget.work,
    ) {
        Ok(fit) => fit,
        Err(e) if e.code == rotational_reduction::UNSUPPORTED => return Ok(None),
        Err(e) => return Err(e),
    };
    // Bring both quantities onto a common primitive by the triangle inequality.
    let bound = (fit.deviation_upper_mm + fit.recognition.distance_upper).next_up();
    Ok((fit.removed_poles > 0 && bound <= budget.tolerance_mm).then_some(fit))
}

fn classify_candidates(
    model: &Model,
    budget: CanonicalCastBudget,
) -> Result<(Vec<Cast>, Vec<HealingStageSkip>)> {
    let mut candidates = Vec::new();
    let mut annotations = Vec::new();
    for face in 0..model.faces.len() {
        let surface = &model.faces[face].surface;
        if exact_affine_plane(surface) {
            continue;
        }
        if let Some(fit) = rotational_candidate(surface, budget)? {
            candidates.push(Cast::Rotational(face, Box::new(fit)));
            if candidates.len() > budget.max_candidates {
                return Err(fail(
                    CANONICAL_CAST_BUDGET,
                    "Too many canonical surface candidates",
                ));
            }
            continue;
        }
        let candidate = classify_surface(surface, budget.tolerance_mm, &budget.work)?;
        if matches!(candidate.class, SurfaceClass::Cylinder | SurfaceClass::Cone) {
            if let Some((primitive, bound)) =
                certify_rotational(surface, &candidate, budget.tolerance_mm)?
            {
                annotations.push(HealingStageSkip {
                    entity: model.1.faces[face],
                    code: CANONICAL_CAST_ANALYTIC_ANNOTATED.into(),
                    message: format!(
                        "Coefficient-certified {primitive:?}; distance bound {bound:.3e} mm; geometry unchanged"
                    ),
                    measured_mm: Some(bound),
                });
                continue;
            }
            let strict = classify_surface(surface, model.tolerance_mm.max(1e-7), &budget.work)?;
            if strict.class == candidate.class {
                continue;
            }
            unsupported_rotational(candidate.class)?;
        }
        if candidate.class == SurfaceClass::Plane {
            candidates.push(Cast::Plane(face));
        }
    }
    if candidates.len() > budget.max_candidates {
        return Err(fail(
            CANONICAL_CAST_BUDGET,
            format!(
                "Canonical-cast candidates {} exceed budget {}",
                candidates.len(),
                budget.max_candidates
            ),
        ));
    }
    Ok((candidates, annotations))
}

fn check_wall(model: &Model, face: usize, max_cells: usize) -> Result<()> {
    let f = &model.faces[face];
    for &wire in std::iter::once(&f.outer).chain(&f.holes) {
        for slot in 0..model.loops[wire].coedges.len() {
            let (status, _) = crate::boundary_agreement::verify_authored_use(
                model,
                face,
                wire,
                slot,
                max_cells.min(100_000),
            )?;
            if status != nurbs_core::curve_surface_agreement::Status::WithinTolerance {
                return Err(fail(
                    CANONICAL_CAST_VALIDATION,
                    format!("Unproved retained boundary on face {face}, loop {wire}, use {slot}"),
                ));
            }
        }
    }
    Ok(())
}

/// Cast eligible faces to affine planes and ruled cylinders or cones.
/// Already minimal rotational faces may be annotated without mutation.
/// A failed area, boundary or validation check discards the whole batch.
pub fn cast_canonical_surfaces(model: &Model, budget: CanonicalCastBudget) -> Result<HealingRun> {
    if !budget.tolerance_mm.is_finite()
        || budget.tolerance_mm <= 0.
        || !budget.area_delta_cap_mm2.is_finite()
        || budget.area_delta_cap_mm2 < 0.
        || !(1..=4096).contains(&budget.max_candidates)
        || !(1..=4096).contains(&budget.ransac_iterations)
        || !(1..=1_000_000).contains(&budget.max_agreement_cells)
    {
        return Err(fail(
            CANONICAL_CAST_BUDGET,
            "Require positive finite tolerance, non-negative area cap and bounded candidate/RANSAC/projection work",
        ));
    }
    model.validate().map_err(|error| {
        fail(
            CANONICAL_CAST_VALIDATION,
            format!("Invalid source model: {}", error.message),
        )
    })?;

    let (candidates, annotations) = classify_candidates(model, budget)?;
    let mut staged = model.clone();
    let mut conversions = Vec::with_capacity(candidates.len());
    let mut before_deviation = 0_f64;
    let mut after_deviation = 0_f64;
    let mut changed_wall = false;
    for candidate in candidates {
        let face = match candidate {
            Cast::Plane(face) => face,
            Cast::Rotational(face, reduced) => {
                let family = match reduced.recognition.primitive {
                    AnalyticPrimitive::Cone { .. } => "cone",
                    AnalyticPrimitive::Cylinder { .. } => "cylinder",
                    _ => {
                        return Err(fail(
                            CANONICAL_CAST_UNSUPPORTED,
                            "Unexpected rotational support",
                        ));
                    }
                };
                let before = face_area(&staged, face, &budget.work)?;
                staged.faces[face].surface = reduced.surface;
                check_wall(&staged, face, budget.max_agreement_cells)?;
                let after = face_area(&staged, face, &budget.work)?;
                let delta = check_area_delta(before, after, budget.area_delta_cap_mm2)?;
                let residual = reduced.recognition.distance_upper;
                before_deviation =
                    before_deviation.max((reduced.deviation_upper_mm + residual).next_up());
                after_deviation = after_deviation.max(residual);
                conversions.push(HealingConversion {
                    entity_id: model.1.faces[face], from: "nurbsBSpline".into(),
                    to: family.into(),
                    rationale: format!(
                        "Removed {} axial poles, displacement <= {:.9e} mm, support residual <= {:.9e} mm, trimmed area delta {:.9e} mm^2, native pcurves retained",
                        reduced.removed_poles, reduced.deviation_upper_mm, residual, delta
                    ),
                });
                changed_wall = true;
                continue;
            }
        };
        let fit = fit_plane(&staged.faces[face].surface, budget)?;
        before_deviation = before_deviation.max(fit.max_deviation_mm);
        let target = target_plane(&staged, face, fit, budget.tolerance_mm)?;
        let replacements = reproject_trims(&staged, face, &target, budget)?;
        let area_before = face_area(&staged, face, &budget.work)?;
        staged.faces[face].surface = target;
        for (wire, index, replacement) in replacements {
            staged.loops[wire].coedges[index] = replacement;
        }
        let area_after = face_area(&staged, face, &budget.work)?;
        let delta = check_area_delta(area_before, area_after, budget.area_delta_cap_mm2)?;
        staged.validate().map_err(|error| {
            fail(
                CANONICAL_CAST_VALIDATION,
                format!("Canonical cast validation failed: {}", error.message),
            )
        })?;
        let target_normal = fit.normal;
        let post = staged.faces[face]
            .surface
            .control_points
            .iter()
            .flatten()
            .map(|point| (dot([point[0], point[1], point[2]], target_normal) + fit.offset).abs())
            .fold(0., f64::max);
        if !post.is_finite() {
            return Err(fail(
                CANONICAL_CAST_VALIDATION,
                "Non-finite post-cast deviation",
            ));
        }
        after_deviation = after_deviation.max(post);
        conversions.push(HealingConversion {
            entity_id: model.1.faces[face],
            from: "nurbsBSpline".into(),
            to: "plane".into(),
            rationale: format!(
                "Best-fit max control deviation {:.9} mm; trimmed area delta {:.9} mm^2; pcurves re-projected",
                fit.max_deviation_mm, delta
            ),
        });
    }

    staged.validate().map_err(|error| {
        fail(
            CANONICAL_CAST_VALIDATION,
            format!("Final canonical-cast validation failed: {}", error.message),
        )
    })?;
    if changed_wall {
        // An authored use may describe only a diagnostic subinterval.
        // Require full coverage even in the presence of such windows.
        staged.validate_continuous(1_000_000).map_err(|error| {
            fail(
                CANONICAL_CAST_VALIDATION,
                format!("Incomplete rotational boundary: {}", error.message),
            )
        })?;
    }
    let fixed = conversions.len();
    let mut stages = vec![HealingStageReport {
        stage: "canonicalCast".into(),
        fixed,
        skipped: 0,
        remaining: 0,
        skipped_details: Vec::new(),
    }];
    if !annotations.is_empty() {
        stages.push(HealingStageReport {
            stage: "analyticRecognition".into(),
            fixed: 0,
            skipped: annotations.len(),
            remaining: 0,
            skipped_details: annotations,
        });
    }
    if fixed == 0 {
        before_deviation = 0.;
        after_deviation = 0.;
    }
    let report = HealingReport {
        input_hash: model_hash(model),
        output_hash: model_hash(&staged),
        status: HealingStatus::Complete,
        operations: Vec::new(),
        gaps: HealingGapSummary {
            before_mm: before_deviation,
            after_mm: after_deviation,
        },
        sewn_edges: Vec::new(),
        conversions,
        displacement: Vec::new(),
        certificates: Vec::new(),
        displacement_budget_mm: 0.,
        cumulative_displacement_mm: 0.,
        unresolved_defects: Vec::new(),
        refusal_reasons: Vec::new(),
        tolerance_unification: None,
        stages,
    };
    report.validate()?;
    Ok(HealingRun {
        model: staged,
        report,
    })
}

#[cfg(test)]
mod tests;
