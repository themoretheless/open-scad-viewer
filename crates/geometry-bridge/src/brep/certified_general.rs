//! Certified deviation for the mesh actually emitted on general NURBS faces:
//! variable rational weights, lofted walls and curved sweep walls.
use super::*;

mod face_deviation;
use face_deviation::face_deviation;

pub const GENERAL_TESSELLATION_CAPABILITY: &str = "certified-general-nurbs-tessellation/1";

fn refuse(message: impl Into<String>) -> nurbs_core::Error {
    nurbs_core::Error::new("BREP_CERTIFIED_TESSELLATION_REFUSED", message)
}

fn straight(edge: &brep_core::Edge) -> bool {
    edge.degenerate || (edge.curve.degree == 1 && edge.curve.control_points.len() == 2)
}

/// Two-sided deviation bound for `nurbs_with_schedule(model, segments, _, false)`.
///
/// Every curved face is bounded over the parameter mesh that is really emitted:
/// [`face_deviation`] covers its triangles and the slivers between a curved trim
/// and its chords. Planar faces are exact interiors; each of their curved
/// boundary edges must also bound a certified curved face, whose bound then
/// covers the shared chord polyline. Edge/pcurve agreement remains the model's
/// validated tolerance contract.
pub fn certified_general_tessellation_deviation(
    model: &brep_core::Model,
    segments: usize,
) -> Result<f64> {
    certified_general_tessellation_deviation_impl(model, segments, true)
}

fn certified_general_tessellation_deviation_impl(
    model: &brep_core::Model,
    segments: usize,
    validate: bool,
) -> Result<f64> {
    if !(1..=32).contains(&segments) {
        return Err(nurbs_core::Error::new(
            "BREP_TESSELLATION_BUDGET_EXHAUSTED",
            "Certified tessellation needs 1..32 subdivisions per patch",
        ));
    }
    if validate {
        model.validate()?;
    }
    if model.bodies.is_empty() || !model.shells.iter().all(|shell| shell.closed) {
        return Err(refuse("Certified general tessellation requires closed solid shells"));
    }
    let registry = EdgeSamplingRegistry::new(model, segments, false)?;
    let owners = BoundaryOwners::new(model);
    let mut maximum = 0f64;
    let mut covered = vec![false; model.edges.len()];
    let mut planar_curved = Vec::new();
    for shell in &model.shells {
        for use_ in &shell.faces {
            let face = &model.faces[use_.face];
            if is_affine_plane(&face.surface, model.tolerance_mm) {
                for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                    for coedge in &model.loops[wire].coedges {
                        if !straight(&model.edges[coedge.edge]) {
                            planar_curved.push(coedge.edge);
                        }
                    }
                }
                continue;
            }
            let boundary = FaceBoundary::sample(model, use_.face, &registry)?;
            let mesh = face_mesh(model, use_.face, segments, &registry, &owners, &boundary, false)?;
            let bound = face_deviation(model, face, mesh, &boundary, &registry, maximum)
                .map_err(|e| refuse(format!("Face {}: {}", use_.face, e.message)))?;
            maximum = maximum.max(bound);
            for &wire in std::iter::once(&face.outer).chain(&face.holes) {
                for coedge in &model.loops[wire].coedges {
                    covered[coedge.edge] = true;
                }
            }
        }
    }
    if let Some(edge) = planar_curved.into_iter().find(|&edge| !covered[edge]) {
        return Err(refuse(format!(
            "Curved edge {edge} bounds only planar faces; its chord deviation is not certified"
        )));
    }
    if !maximum.is_finite() {
        return Err(refuse("Certified general deviation is not finite"));
    }
    Ok(maximum)
}

/// The mesh that [`certified_deviation`] bounds, for a caller that needs the pair.
pub fn certified_mesh(model: &brep_core::Model, segments: usize) -> Result<Tessellation> {
    nurbs_with_schedule(model, segments, FreeformTessNote::SampledUncertified, false)
}

/// Analytic shells keep their closed-form bounds; general NURBS faces fall
/// back to the emitted-mesh cell bound. Returns the bound and capability.
/// State carried across a subdivision search: whether the analytic
/// classification is known to refuse this model, which no count changes.
#[derive(Default)]
pub struct CertifiedSearchState {
    pub analytic_refused: bool,
}

pub fn certified_deviation(
    model: &brep_core::Model,
    segments: usize,
) -> Result<(f64, &'static str)> {
    let mut state = CertifiedSearchState::default();
    certified_deviation_with_state(model, segments, &mut state, false)
}

/// [`certified_deviation`] reusing the search state, so a structural refusal
/// does not rescan every chart or reclasify the model per subdivision count.
pub fn certified_deviation_with_state(
    model: &brep_core::Model,
    segments: usize,
    state: &mut CertifiedSearchState,
    model_validated: bool,
) -> Result<(f64, &'static str)> {
    // The analytic classification is count-independent: once it reports
    // unsupported geometry for this model, every count refuses the same way.
    if !state.analytic_refused {
        match brep_core::analysis::certified_tessellation_deviation(model, segments) {
            Ok(bound) => return Ok((bound, CERTIFIED_TESSELLATION_CAPABILITY)),
            Err(error) if error.code == "BREP_CERTIFIED_TESSELLATION_REFUSED" => {
                state.analytic_refused = true;
            }
            Err(error) => return Err(error),
        }
    }
    certified_general_tessellation_deviation_impl(model, segments, !model_validated)
        .map(|bound| (bound, GENERAL_TESSELLATION_CAPABILITY))
}
