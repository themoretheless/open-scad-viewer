//! Iterative, reversible simplification of planar, cylindrical and conical faces.
//! Validate and audit each staged replacement before evaluating per-step
//! and cumulative volume drift. Rotational reductions keep the native chart.

use super::*;
use crate::TopoId;
use crate::analysis::surface_classify::classify_surface;
use nurbs_core::surface::Surface;
use std::sync::Arc;

pub const SIMPLIFY_INVALID: &str = "BREP_SIMPLIFY_INVALID";
pub const SIMPLIFY_UNKNOWN_FACE: &str = "BREP_SIMPLIFY_UNKNOWN_FACE";
pub const SIMPLIFY_VOLUME_DRIFT: &str = "BREP_SIMPLIFY_VOLUME_DRIFT";
pub const SIMPLIFY_NEIGHBOR_DRIFT: &str = "BREP_SIMPLIFY_NEIGHBOR_DRIFT";
pub const SIMPLIFY_CYLINDER_UNSUPPORTED: &str = "BREP_SIMPLIFY_CYLINDER_UNSUPPORTED";
const BUDGET_EXHAUSTED: &str = "NURBS_RESOURCE_LIMIT";

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimplifyOptions {
    /// Plane sample tolerance and rotational displacement ceiling.
    pub tolerance_mm: f64,
    /// Per-step and cumulative |ΔV/V| ceiling.
    pub max_relative_volume_delta: f64,
    pub planes: bool,
    pub cylinders: bool,
    pub cones: bool,
    /// Stop after this many accepted edits. A zero limit replays the original.
    pub max_replacements: Option<usize>,
}

impl Default for SimplifyOptions {
    fn default() -> Self {
        Self {
            tolerance_mm: 1e-3,
            max_relative_volume_delta: 1e-6,
            planes: true,
            cylinders: false,
            cones: false,
            max_replacements: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimplificationSkip {
    pub face_id: TopoId,
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SimplifyReport {
    pub analytic_faces_before: usize,
    pub analytic_faces_after: usize,
    pub total_faces: usize,
    pub scanned_faces: usize,
    pub plane_replacements: usize,
    pub cylinder_replacements: usize,
    pub cone_replacements: usize,
    pub removed_poles: usize,
    pub volume_before_mm3: f64,
    pub volume_after_mm3: f64,
    pub abs_relative_delta_volume: f64,
    pub max_deviation_mm: f64,
    pub max_boundary_deviation_mm: f64,
    pub max_neighbor_vertex_displacement_mm: f64,
    pub skipped: Vec<SimplificationSkip>,
}

/// One reversible replacement. The public original surface is accompanied by
/// the complete pre-step state so rollback also restores compatible pcurves,
/// edge curves and vertices, not merely an isolated surface definition.
#[derive(Clone, Debug)]
pub struct SimplificationRecord {
    pub face_id: TopoId,
    pub face_index: usize,
    pub original_surface: Surface,
    pub target: SurfaceClass,
    pub analytic_residual_mm: Option<f64>,
    pub removed_poles: usize,
    pub max_deviation_mm: f64,
    pub max_boundary_deviation_mm: f64,
    pub max_neighbor_vertex_displacement_mm: f64,
    before: Arc<Model>,
}

#[derive(Clone, Debug, Default)]
pub struct SimplificationLog {
    pub replacements: Vec<SimplificationRecord>,
}

impl SimplificationLog {
    pub fn len(&self) -> usize {
        self.replacements.len()
    }

    pub fn is_empty(&self) -> bool {
        self.replacements.is_empty()
    }
}

#[derive(Clone, Debug)]
pub struct SimplifyRun {
    pub model: Model,
    pub report: SimplifyReport,
    pub log: SimplificationLog,
}

fn relative_delta(before: f64, after: f64) -> Result<f64> {
    if !before.is_finite() || !after.is_finite() || before.abs() <= f64::MIN_POSITIVE {
        return Err(error(
            SIMPLIFY_INVALID,
            "Simplification needs finite, non-zero signed volume",
        ));
    }
    Ok((after - before).abs() / before.abs())
}

fn analytic_face_count(model: &Model, budget: &Budget) -> Result<usize> {
    let mut count = 0;
    for face in &model.faces {
        let class = classify_surface(&face.surface, model.tolerance_mm.max(1e-7), budget)?;
        count += usize::from(class.class != SurfaceClass::Freeform);
    }
    Ok(count)
}

fn boundary_vertices(model: &Model, face: usize) -> BTreeSet<usize> {
    let mut vertices = BTreeSet::new();
    for &ring in std::iter::once(&model.faces[face].outer).chain(&model.faces[face].holes) {
        for coedge in &model.loops[ring].coedges {
            vertices.extend(model.edges[coedge.edge].vertices);
        }
    }
    vertices
}

fn neighbor_vertex_displacement(before: &Model, after: &Model, face: usize) -> f64 {
    boundary_vertices(before, face)
        .into_iter()
        .map(|vertex| dist(before.vertices[vertex].point, after.vertices[vertex].point))
        .fold(0., f64::max)
}

/// Restore the valid state immediately before the replacement of `face`.
/// Later replacements are rolled back with it, giving deterministic stepwise
/// undo while preserving every earlier accepted simplification.
pub fn rollback_simplification(run: &SimplifyRun, face: TopoId) -> Result<Model> {
    let record = run
        .log
        .replacements
        .iter()
        .find(|record| record.face_id == face)
        .ok_or_else(|| {
            error(
                SIMPLIFY_UNKNOWN_FACE,
                format!("No simplification record for topology {face}"),
            )
        })?;
    let restored = record.before.as_ref().clone();
    restored.validate()?;
    crate::solid_audit::audit_solid(&restored)?;
    Ok(restored)
}

/// Whether an enabled analytic family may replace the support of `face`.
fn is_candidate(
    staged: &Model,
    face: usize,
    options: &SimplifyOptions,
    budget: &Budget,
) -> Result<bool> {
    let strict = classify_surface(
        &staged.faces[face].surface,
        staged.tolerance_mm.max(1e-7),
        budget,
    )?;
    let rotational = options.cylinders || options.cones;
    let carrier = &staged.faces[face].surface;
    if strict.class != SurfaceClass::Freeform {
        // An already analytic but over-specified support can still
        // shed axial knots and poles. A minimal patch is a no-op.
        let redundant = carrier.control_points.len() > 2 && carrier.control_points[0].len() > 2;
        if !rotational
            || !redundant
            || !matches!(strict.class, SurfaceClass::Cylinder | SurfaceClass::Cone)
        {
            return Ok(false);
        }
    }
    let candidate = classify_surface(carrier, options.tolerance_mm, budget)?;
    if candidate.class == SurfaceClass::Plane {
        if !options.planes || strict.class != SurfaceClass::Freeform {
            return Ok(false);
        }
    } else if !rotational {
        return Ok(false);
    }
    Ok(true)
}

/// Checks the volume and neighbor contracts of one replacement: the accepted
/// neighbor displacement, or the skip code and message.
fn replacement_drift(
    before: &Model,
    after: &Model,
    face: usize,
    [initial_volume, staged_volume, after_volume]: [f64; 3],
    options: &SimplifyOptions,
) -> Result<std::result::Result<f64, (&'static str, String)>> {
    let step_delta = relative_delta(staged_volume, after_volume)?;
    let cumulative_delta = relative_delta(initial_volume, after_volume)?;
    if step_delta > options.max_relative_volume_delta
        || cumulative_delta > options.max_relative_volume_delta
    {
        return Ok(Err((
            SIMPLIFY_VOLUME_DRIFT,
            format!(
                "Relative volume delta {step_delta} step / {cumulative_delta} cumulative exceeds {}",
                options.max_relative_volume_delta
            ),
        )));
    }
    let neighbor_displacement = neighbor_vertex_displacement(before, after, face);
    let neighbor_surface_changed = before
        .faces
        .iter()
        .zip(&after.faces)
        .enumerate()
        .any(|(index, (old, new))| index != face && old.surface != new.surface);
    if neighbor_surface_changed || neighbor_displacement > before.tolerance_mm.max(1e-7) {
        return Ok(Err((
            SIMPLIFY_NEIGHBOR_DRIFT,
            format!(
                "Shared vertex displacement {neighbor_displacement} or neighbor surface change exceeds the replacement contract"
            ),
        )));
    }
    Ok(Ok(neighbor_displacement))
}

/// Simplify enabled analytic families one face at a time. Failed candidates are
/// reported and not committed; resource exhaustion and invalid input remain
/// hard errors. The default keeps the original plane-only behaviour.
pub fn simplify_to_analytic(
    model: &Model,
    options: SimplifyOptions,
    budget: &Budget,
) -> Result<SimplifyRun> {
    if !options.tolerance_mm.is_finite()
        || options.tolerance_mm <= 0.
        || !options.max_relative_volume_delta.is_finite()
        || options.max_relative_volume_delta < 0.
    {
        return Err(error(
            SIMPLIFY_INVALID,
            "Simplification tolerance must be positive and the volume ceiling finite and non-negative",
        ));
    }
    model.validate()?;
    crate::solid_audit::audit_solid(model)?;
    let analytic_faces_before = analytic_face_count(model, budget)?;
    let initial_volume = volume_of(model)?;
    let mut staged = model.clone();
    let mut staged_volume = initial_volume;
    let mut log = SimplificationLog::default();
    let mut skipped = Vec::new();
    let mut max_deviation_mm = 0f64;
    let mut max_boundary_deviation_mm = 0f64;
    let mut max_neighbor_vertex_displacement_mm = 0f64;
    let mut guard = budget.guard("simplify-to-analytic");

    let mut scanned_faces = 0;
    for face in 0..model.faces.len() {
        if options.max_replacements == Some(log.len()) {
            break;
        }
        guard.tick()?;
        scanned_faces += 1;
        let face_id = *model.1.faces.get(face).ok_or_else(|| {
            error(
                SIMPLIFY_INVALID,
                format!("No persistent id for face {face}"),
            )
        })?;
        if !is_candidate(&staged, face, &options, budget)? {
            continue;
        }
        let before = staged.clone();
        let snapped = match snap_face_to_analytic(&before, face, options.tolerance_mm, budget) {
            Ok(report) => report,
            Err(failure) => {
                if failure.code == BUDGET_EXHAUSTED {
                    return Err(failure);
                }
                skipped.push(SimplificationSkip {
                    face_id,
                    code: failure.code.to_string(),
                    message: failure.message,
                });
                continue;
            }
        };
        let target = match snapped.target_kind {
            "plane" if options.planes => SurfaceClass::Plane,
            "cylinder" if options.cylinders => SurfaceClass::Cylinder,
            "cone" if options.cones => SurfaceClass::Cone,
            _ => continue,
        };
        let after = snapped.model;
        if after.faces[face].surface == before.faces[face].surface {
            continue;
        }
        after.validate()?;
        crate::solid_audit::audit_solid(&after)?;
        let after_volume = volume_of(&after)?;
        let volumes = [initial_volume, staged_volume, after_volume];
        let neighbor_displacement =
            match replacement_drift(&before, &after, face, volumes, &options)? {
                Ok(displacement) => displacement,
                Err((code, message)) => {
                    skipped.push(SimplificationSkip {
                        face_id,
                        code: code.into(),
                        message,
                    });
                    continue;
                }
            };

        max_deviation_mm = max_deviation_mm.max(snapped.max_deviation_mm);
        max_boundary_deviation_mm =
            max_boundary_deviation_mm.max(snapped.max_boundary_deviation_mm);
        max_neighbor_vertex_displacement_mm =
            max_neighbor_vertex_displacement_mm.max(neighbor_displacement);
        log.replacements.push(SimplificationRecord {
            face_id,
            face_index: face,
            original_surface: before.faces[face].surface.clone(),
            target,
            analytic_residual_mm: snapped.analytic_residual_mm,
            removed_poles: snapped.removed_poles,
            max_deviation_mm: snapped.max_deviation_mm,
            max_boundary_deviation_mm: snapped.max_boundary_deviation_mm,
            max_neighbor_vertex_displacement_mm: neighbor_displacement,
            before: Arc::new(before),
        });
        staged = after;
        staged_volume = after_volume;
        guard.check()?;
    }

    staged.validate()?;
    crate::solid_audit::audit_solid(&staged)?;
    let analytic_faces_after = analytic_face_count(&staged, budget)?;
    let abs_relative_delta_volume = relative_delta(initial_volume, staged_volume)?;
    let count = |class| {
        log.replacements
            .iter()
            .filter(|r| r.target == class)
            .count()
    };
    Ok(SimplifyRun {
        model: staged,
        report: SimplifyReport {
            analytic_faces_before,
            analytic_faces_after,
            total_faces: model.faces.len(),
            scanned_faces,
            plane_replacements: count(SurfaceClass::Plane),
            cylinder_replacements: count(SurfaceClass::Cylinder),
            cone_replacements: count(SurfaceClass::Cone),
            removed_poles: log.replacements.iter().map(|r| r.removed_poles).sum(),
            volume_before_mm3: initial_volume,
            volume_after_mm3: staged_volume,
            abs_relative_delta_volume,
            max_deviation_mm,
            max_boundary_deviation_mm,
            max_neighbor_vertex_displacement_mm,
            skipped,
        },
        log,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn budget() -> Budget {
        Budget::new(30_000_000, 8, 120_000).unwrap()
    }

    fn noisy_cuboid(noisy_faces: &[usize]) -> Model {
        let mut model = crate::cuboid([0.; 3], [4., 3., 2.]).unwrap();
        for &face in noisy_faces {
            model.faces[face].surface =
                crate::freeform_cuboid::as_uniform_bicubic(&model.faces[face].surface).unwrap();
            for (i, row) in model.faces[face]
                .surface
                .control_points
                .iter_mut()
                .enumerate()
            {
                for (j, point) in row.iter_mut().enumerate() {
                    if (1..=2).contains(&i) && (1..=2).contains(&j) {
                        let sign = if (i + j) % 2 == 0 { 1. } else { -1. };
                        point[2] += sign * 1e-5;
                    }
                }
            }
        }
        model.validate().unwrap();
        model
    }

    #[test]
    fn iterative_plane_simplification_preserves_volume_and_supports_step_rollback() {
        let model = noisy_cuboid(&[0, 1]);
        let run = simplify_to_analytic(&model, SimplifyOptions::default(), &budget()).unwrap();
        println!(
            "analytic faces: {} -> {}; |dV/V| = {:.17e}",
            run.report.analytic_faces_before,
            run.report.analytic_faces_after,
            run.report.abs_relative_delta_volume
        );
        assert_eq!(run.report.total_faces, 6);
        assert_eq!(run.report.analytic_faces_before, 4);
        assert_eq!(run.report.analytic_faces_after, 6, "{:#?}", run.report);
        assert!(run.report.analytic_faces_after > run.report.analytic_faces_before);
        assert_eq!(run.report.plane_replacements, 2);
        assert_eq!(run.report.cylinder_replacements, 0);
        assert_eq!(run.log.len(), 2);
        assert!(run.report.abs_relative_delta_volume < 1e-6);
        assert!(run.report.max_neighbor_vertex_displacement_mm <= model.tolerance_mm.max(1e-7));
        assert!(run.skipped_is_empty());

        for record in &run.log.replacements {
            let restored = rollback_simplification(&run, record.face_id).unwrap();
            restored.validate().unwrap();
            crate::solid_audit::audit_solid(&restored).unwrap();
            assert_eq!(restored.1.faces[record.face_index], record.face_id);
            assert_eq!(
                restored.faces[record.face_index].surface,
                record.original_surface
            );
        }
        let first = rollback_simplification(&run, run.log.replacements[0].face_id).unwrap();
        assert_eq!(first, model);
    }

    #[test]
    fn enabling_rotational_reduction_does_not_disable_plane_simplification() {
        let model = noisy_cuboid(&[0]);
        let options = SimplifyOptions {
            cylinders: true,
            ..SimplifyOptions::default()
        };
        let run = simplify_to_analytic(&model, options, &budget()).unwrap();
        assert_eq!(run.report.plane_replacements, 1);
        assert_eq!(run.report.cylinder_replacements, 0);
        assert_eq!(run.report.cone_replacements, 0);
    }

    impl SimplifyRun {
        fn skipped_is_empty(&self) -> bool {
            self.report.skipped.is_empty()
        }
    }
}
