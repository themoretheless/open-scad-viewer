use super::*;
use crate::analysis::surface_classify::classify_surface;
use crate::watertight::Closure;
use nurbs_core::analysis::analytic_recognition::AnalyticPrimitive;
use nurbs_core::curve::CurveSampler;
use nurbs_core::editing::rotational_reduction::{
    UNSUPPORTED as REDUCTION_UNSUPPORTED, reduce_revolved_surface,
};
use nurbs_core::foundation::min_zone_fit::min_zone_flatness;
use nurbs_core::surface::{Surface, SurfaceRefSampler};

const FIT_SAMPLES: usize = 9;
const BOUNDARY_WEIGHT: usize = 16;
const EDGE_SAMPLES: usize = 16;
const WATERTIGHT_CELLS: usize = 10_000;

/// Result of simplifying one freeform face without changing its neighbours.
#[derive(Clone, Debug)]
pub struct SnapReport {
    pub model: Model,
    pub face: usize,
    pub snapped_faces: usize,
    pub target_kind: &'static str,
    pub analytic_faces_before: usize,
    pub analytic_faces_after: usize,
    /// The plane fit is sampled. For a rotational face this bounds the
    /// deviation at every UV in the original tensor domain.
    pub max_deviation_mm: f64,
    pub analytic_residual_mm: Option<f64>,
    pub axial_direction: Option<&'static str>,
    pub removed_poles: usize,
    /// Boundary discrepancy before replacement. It must be within the model
    /// tolerance so the shared contour is not pulled away from its neighbors.
    pub max_boundary_deviation_mm: f64,
    pub watertight_before: Closure,
    pub watertight_after: Closure,
    pub audit: SolidAuditCertificate,
}

struct BoundaryFit {
    plane: PlaneEq,
    origin: [f64; 3],
    /// Points of the edges, those of the outer contour first.
    points: Vec<[f64; 3]>,
    /// Control points of the edges: the patch covers them all.
    controls: Vec<[f64; 3]>,
    max_deviation: f64,
}

fn analytic_face_count(model: &Model, budget: &Budget) -> Result<usize> {
    let mut count = 0;
    for face in &model.faces {
        let class = classify_surface(&face.surface, model.tolerance_mm.max(1e-7), budget)?;
        count += usize::from(class.class != SurfaceClass::Freeform);
    }
    Ok(count)
}

fn sample_grid(surface: &Surface, guard: &mut BudgetGuard) -> Result<Vec<[f64; 3]>> {
    let sampler = SurfaceRefSampler::new(surface)?;
    let domain_u = [
        surface.knots_u[surface.degree_u],
        surface.knots_u[surface.knots_u.len() - 1 - surface.degree_u],
    ];
    let domain_v = [
        surface.knots_v[surface.degree_v],
        surface.knots_v[surface.knots_v.len() - 1 - surface.degree_v],
    ];
    let mut points = Vec::with_capacity(FIT_SAMPLES * FIT_SAMPLES);
    for i in 0..FIT_SAMPLES {
        for j in 0..FIT_SAMPLES {
            guard.tick()?;
            let u =
                domain_u[0] + (i as f64 + 0.5) / FIT_SAMPLES as f64 * (domain_u[1] - domain_u[0]);
            let v =
                domain_v[0] + (j as f64 + 0.5) / FIT_SAMPLES as f64 * (domain_v[1] - domain_v[0]);
            points.push(sampler.point(u, v)?);
        }
    }
    Ok(points)
}

/// Fit the shared contour independently of the freeform interior. The target
/// is constrained to this plane, rather than allowing an interior-only LS fit
/// to move the contour away from the adjacent faces. The control points of
/// every edge, straight or curved, outer or of a hole, lie within the model
/// tolerance of the plane, and so do the edges.
fn boundary_fit(source: &Model, face: usize, guard: &mut BudgetGuard) -> Result<BoundaryFit> {
    let boundary = &source.faces[face];
    let mut points: Vec<[f64; 3]> = Vec::new();
    let mut controls: Vec<[f64; 3]> = Vec::new();
    let mut outer = 0;
    for ring in std::iter::once(boundary.outer).chain(boundary.holes.iter().copied()) {
        for coedge in &source.loops[ring].coedges {
            guard.tick()?;
            let edge = &source.edges[coedge.edge];
            if edge.degenerate {
                return Err(error(
                    SNAP_UNSUPPORTED,
                    format!("Edge {} is a pole", coedge.edge),
                ));
            }
            controls.extend(edge.curve.control_points.iter().map(|p| [p[0], p[1], p[2]]));
            let sampler = CurveSampler::new(&edge.curve)?;
            let steps = if edge.curve.degree == 1 {
                1
            } else {
                EDGE_SAMPLES
            };
            for i in 0..steps {
                let share = i as f64 / steps as f64;
                let along = if coedge.reversed { 1. - share } else { share };
                points.push(sampler.point_at_fraction3(along)?);
            }
        }
        if ring == boundary.outer {
            outer = points.len();
        }
    }
    let mut origin = [0.; 3];
    let mut newell = [0.; 3];
    for i in 0..outer {
        let (p, q) = (points[i], points[(i + 1) % outer]);
        origin = add(origin, p);
        newell[0] += (p[1] - q[1]) * (p[2] + q[2]);
        newell[1] += (p[2] - q[2]) * (p[0] + q[0]);
        newell[2] += (p[0] - q[0]) * (p[1] + q[1]);
    }
    origin = mul(origin, 1. / outer as f64);
    let length = norm(newell);
    if !length.is_finite() || length <= 1e-12 {
        return Err(error(SNAP_UNSUPPORTED, "Snap boundary has no stable plane"));
    }
    let normal = mul(newell, 1. / length);
    let plane = PlaneEq {
        normal,
        offset: dot(normal, origin),
    };
    let distance_to_plane = |p: &[f64; 3]| dot(sub(*p, origin), normal).abs();
    let max_deviation = controls.iter().map(distance_to_plane).fold(0., f64::max);
    let boundary_tolerance = source.tolerance_mm.max(1e-7);
    if max_deviation > boundary_tolerance {
        return Err(error(
            SNAP_UNSUPPORTED,
            format!(
                "Boundary plane discrepancy {max_deviation} exceeds model tolerance {boundary_tolerance}; constrained snap would move shared edges"
            ),
        ));
    }
    Ok(BoundaryFit {
        plane,
        origin,
        points,
        controls,
        max_deviation,
    })
}

fn target_patch(boundary: &BoundaryFit) -> Result<Surface> {
    let (u, v) = super::rims::plane_basis(boundary.plane.normal);
    let mut min = [f64::INFINITY; 2];
    let mut max = [f64::NEG_INFINITY; 2];
    for p in &boundary.controls {
        let d = sub(*p, boundary.origin);
        let uv = [dot(d, u), dot(d, v)];
        for axis in 0..2 {
            min[axis] = min[axis].min(uv[axis]);
            max[axis] = max[axis].max(uv[axis]);
        }
    }
    let span_u = max[0] - min[0];
    let span_v = max[1] - min[1];
    if !span_u.is_finite() || !span_v.is_finite() || span_u <= 1e-12 || span_v <= 1e-12 {
        return Err(error(
            SNAP_UNSUPPORTED,
            "Snap boundary has a degenerate UV extent",
        ));
    }
    let origin = add(add(boundary.origin, mul(u, min[0])), mul(v, min[1]));
    let du = mul(u, span_u);
    let dv = mul(v, span_v);
    Ok(Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![origin.to_vec(), add(origin, dv).to_vec()],
            vec![add(origin, du).to_vec(), add(add(origin, du), dv).to_vec()],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    })
}

/// Give every use of an edge on the face the coordinates of the flat patch;
/// the edges themselves stay.
fn flatten_uses(staged: &mut Model, face: usize, patch: &Surface) -> Result<()> {
    let frame = super::replace::plane_frame(patch)
        .ok_or_else(|| error(SNAP_UNSUPPORTED, "Snap boundary has a degenerate UV extent"))?;
    let record = staged.faces[face].clone();
    for ring in std::iter::once(record.outer).chain(record.holes) {
        for slot in 0..staged.loops[ring].coedges.len() {
            let coedge = &staged.loops[ring].coedges[slot];
            let (edge, reversed) = (coedge.edge, coedge.reversed);
            let mut curve = staged.edges[edge].curve.clone();
            if reversed {
                curve = curve.reverse()?;
            }
            let pcurve = super::replace::frame_pcurve(&curve, &frame, |uv| {
                format!("Edge {edge} projection leaves the snapped plane (uv {uv:?})")
            })?;
            staged.loops[ring].coedges[slot] = crate::Coedge::new(edge, reversed, pcurve);
        }
    }
    Ok(())
}

fn rotational_boundary(
    source: &Model,
    face: usize,
    target: &Surface,
    guard: &mut BudgetGuard,
) -> Result<f64> {
    let original = &source.faces[face].surface;
    let original_sampler = SurfaceRefSampler::new(original)?;
    let target_sampler = SurfaceRefSampler::new(target)?;
    let boundary_face = &source.faces[face];
    let mut max_boundary_deviation = 0f64;
    for wire in std::iter::once(boundary_face.outer).chain(boundary_face.holes.iter().copied()) {
        for coedge in &source.loops[wire].coedges {
            guard.tick()?;
            let pcurve_sampler = CurveSampler::new(&coedge.pcurve)?;
            use crate::body_analysis::model_validation::{
                resolve_coedge_uv_window, sample_pcurve_uv,
            };
            let window = resolve_coedge_uv_window(
                coedge,
                &pcurve_sampler,
                source.edges[coedge.edge].curve.domain(),
            )?;
            for sample in 0..=16 {
                let uv = sample_pcurve_uv(&pcurve_sampler, window, sample as f64 / 16.)?;
                let uv = nurbs_core::periodic_trim::wrapped_surface_parameters(original, uv)?;
                let a = original_sampler.point(uv[0], uv[1])?;
                let b = target_sampler.point(uv[0], uv[1])?;
                max_boundary_deviation = max_boundary_deviation.max(dist(a, b));
            }
        }
    }
    if max_boundary_deviation > source.tolerance_mm.max(1e-7) {
        return Err(error(
            SNAP_UNSUPPORTED,
            format!("Rotational snap would move the shared boundary by {max_boundary_deviation}"),
        ));
    }
    Ok(max_boundary_deviation)
}

/// The plane of the shared contour, if the whole surface is near it: the flat
/// patch, the largest sampled deviation and that of the contour.
fn plane_target(
    source: &Model,
    face: usize,
    tolerance: f64,
    guard: &mut BudgetGuard,
) -> Result<(Surface, f64, f64)> {
    let grid = sample_grid(&source.faces[face].surface, guard)?;
    let boundary = boundary_fit(source, face, guard)?;
    let mut weighted = grid.clone();
    for &point in &boundary.points {
        weighted.extend(std::iter::repeat_n(point, BOUNDARY_WEIGHT));
    }
    let zone = min_zone_flatness(&weighted).map_err(|e| {
        error(
            SNAP_UNSUPPORTED,
            format!("Boundary-weighted plane fit failed: {}", e.message),
        )
    })?;
    if zone.report.zone_width > 2. * tolerance
        || 1. - dot(zone.plane_normal, boundary.plane.normal).abs() > 0.05
    {
        return Err(error(
            SNAP_NO_FIT,
            format!("Face {face} has no boundary-compatible plane within tolerance {tolerance}"),
        ));
    }
    let max_deviation = grid
        .iter()
        .map(|&p| (dot(boundary.plane.normal, p) - boundary.plane.offset).abs())
        .fold(0., f64::max);
    if max_deviation > tolerance {
        return Err(error(
            SNAP_NO_FIT,
            format!("Face {face} plane deviation {max_deviation} exceeds tolerance {tolerance}"),
        ));
    }
    Ok((
        target_patch(&boundary)?,
        max_deviation,
        boundary.max_deviation,
    ))
}

/// Constrain a plane to the shared contour or reduce the carrier along
/// its linear ruling. The latter keeps both native clocks so every pcurve,
/// including a reversed seam or subcurve, retains its original parameters.
pub fn snap_face_to_analytic(
    model: &Model,
    face: usize,
    tolerance: f64,
    budget: &Budget,
) -> Result<SnapReport> {
    if !tolerance.is_finite() || tolerance <= 0. {
        return Err(error(
            SNAP_INVALID,
            "Snap tolerance must be finite and positive",
        ));
    }
    let snapshot = ModelSnapshot::new(model.clone())?;
    let source = snapshot.model();
    if face >= source.faces.len() {
        return Err(error(SNAP_INVALID, format!("Face {face} is out of range")));
    }
    let mut guard = budget.guard("snap-face-to-analytic");
    guard.check()?;
    let class = classify_surface(&source.faces[face].surface, tolerance, budget)?;
    let (mut analytic_residual_mm, mut axial_direction, mut removed_poles) = (None, None, 0);
    let flat = match (
        class.class,
        plane_target(source, face, tolerance, &mut guard),
    ) {
        (SurfaceClass::Cylinder | SurfaceClass::Cone, _) => None,
        (SurfaceClass::Plane, found) => Some(found?),
        // A slight bulge can look like a part of a huge sphere.
        (_, Err(e)) if e.code == SNAP_NO_FIT || e.code == SNAP_UNSUPPORTED => None,
        (_, found) => Some(found?),
    };
    let (target, target_kind, max_deviation, max_boundary_deviation) = match flat {
        Some((target, deviation, boundary)) => (target, "plane", deviation, boundary),
        None => {
            let fit = reduce_revolved_surface(
                &source.faces[face].surface,
                tolerance,
                source.tolerance_mm.min(1e-7),
                budget,
            )
            .map_err(|e| {
                if e.code == REDUCTION_UNSUPPORTED {
                    error(SNAP_NO_FIT, format!("Face {face}: {}", e.message))
                } else {
                    e
                }
            })?;
            let kind = match fit.recognition.primitive {
                AnalyticPrimitive::Cylinder { .. } => "cylinder",
                AnalyticPrimitive::Cone { .. } => "cone",
                _ => return Err(error(SNAP_NO_FIT, "Unsupported rotational carrier")),
            };
            let boundary = rotational_boundary(source, face, &fit.surface, &mut guard)?;
            analytic_residual_mm = Some(fit.recognition.distance_upper);
            axial_direction = Some(if fit.axial_u { "u" } else { "v" });
            removed_poles = fit.removed_poles;
            (fit.surface, kind, fit.deviation_upper_mm, boundary)
        }
    };
    let watertight_before = crate::watertight::inspect(source, WATERTIGHT_CELLS)?;
    if watertight_before.status != Closure::WithinTolerance {
        return Err(error(
            SNAP_UNSUPPORTED,
            format!(
                "Snap requires a watertight source, got {:?}",
                watertight_before.status
            ),
        ));
    }
    let analytic_faces_before = analytic_face_count(source, budget)?;
    let mut staged = source.clone();
    if target_kind == "plane" {
        flatten_uses(&mut staged, face, &target)?;
    }
    staged.faces[face].surface = target;
    // The sampled diagnostic above cannot admit an inconsistent
    // boundary. Check every lifted edge on its entire active window.
    staged.validate_continuous(200_000)?;
    let rebuilt = complete_incremental_rebuild(source, staged, &[face], budget)?;
    let audit = match &rebuilt.validation.full_audit {
        Some(audit) => audit.clone(),
        None => crate::solid_audit::audit_solid(&rebuilt.model)?,
    };
    let staged = rebuilt.model;
    let watertight_after = crate::watertight::inspect(&staged, WATERTIGHT_CELLS)?;
    if watertight_after.status != Closure::WithinTolerance {
        return Err(error(
            SNAP_UNSUPPORTED,
            format!(
                "Snap would reduce watertight closure to {:?}",
                watertight_after.status
            ),
        ));
    }
    let analytic_faces_after = analytic_face_count(&staged, budget)?;
    guard.check()?;
    Ok(SnapReport {
        model: staged,
        face,
        snapped_faces: 1,
        target_kind,
        analytic_faces_before,
        analytic_faces_after,
        max_deviation_mm: max_deviation,
        analytic_residual_mm,
        axial_direction,
        removed_poles,
        max_boundary_deviation_mm: max_boundary_deviation,
        watertight_before: watertight_before.status,
        watertight_after: watertight_after.status,
        audit,
    })
}
