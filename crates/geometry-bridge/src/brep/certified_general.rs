//! Certified deviation for the mesh actually emitted on general NURBS faces:
//! variable rational weights, lofted walls and curved sweep walls.
use super::*;

pub const GENERAL_TESSELLATION_CAPABILITY: &str = "certified-general-nurbs-tessellation/1";

fn refuse(message: impl Into<String>) -> nurbs_core::Error {
    nurbs_core::Error::new("BREP_CERTIFIED_TESSELLATION_REFUSED", message)
}

/// First C0-knot cell crossing of one face's emitted grid, if any.
fn face_kink_error(
    model: &brep_core::Model,
    face: &brep_core::Face,
    face_index: usize,
    segments: usize,
    registry: &EdgeSamplingRegistry,
) -> Result<Option<nurbs_core::Error>> {
    let Some(mesh) = rectangular_face(model, face, segments, registry)? else {
        return Ok(None);
    };
    let columns = mesh.uv.iter().take_while(|uv| uv[1] == mesh.uv[0][1]).count();
    if columns < 2 || mesh.uv.len() % columns != 0 || mesh.uv.len() / columns < 2 {
        return Ok(None);
    }
    let rows = mesh.uv.len() / columns;
    for y in 0..rows - 1 {
        for x in 0..columns - 1 {
            let a = y * columns + x;
            let c = a + columns + 1;
            let domain = [[mesh.uv[a][0], mesh.uv[c][0]], [mesh.uv[a][1], mesh.uv[c][1]]];
            if let Err(error) = nurbs_core::surface_chord_bound::cell_crosses_kink(&face.surface, domain) {
                return Ok(Some(refuse(format!(
                    "Face {face_index} cell bound: {}",
                    error.message
                ))));
            }
        }
    }
    Ok(None)
}

fn straight(edge: &brep_core::Edge) -> bool {
    edge.degenerate || (edge.curve.degree == 1 && edge.curve.control_points.len() == 2)
}

/// Two-sided deviation bound for `nurbs_with_schedule(model, segments, _, false)`.
///
/// Curved faces must take the rectangular full-chart mesher. Each emitted grid
/// cell is bounded by the second-order Taylor enclosure of the original
/// rational surface over that cell plus the certified displacement between
/// `S(uv)` and every emitted (possibly shared edge) vertex. The parameter
/// triangles cover the face chart, so the cell maximum bounds both
/// surface-to-mesh and mesh-to-surface distance. Planar faces are exact
/// interiors; each of their curved boundary edges must also bound a certified
/// curved face, whose boundary cells then bound the shared chord polyline.
/// Trimmed curved faces (holes, curved or interior pcurves) refuse with
/// `BREP_CERTIFIED_TESSELLATION_TRIMMED_REFUSED`; cells that cross a knot
/// below C1 refuse with `BREP_CERTIFIED_TESSELLATION_REFUSED`. Edge/pcurve
/// agreement remains the model's validated tolerance contract.
pub fn certified_general_tessellation_deviation(
    model: &brep_core::Model,
    segments: usize,
) -> Result<f64> {
    let mut hint = None;
    certified_general_tessellation_deviation_with_hint(model, segments, &mut hint)
}

/// [`certified_general_tessellation_deviation`] with a kink-face hint. A
/// C0 knot can reject multiple grids. Check the previous failing face first,
/// then rescan every chart if the current grid aligns with that knot.
pub fn certified_general_tessellation_deviation_with_hint(
    model: &brep_core::Model,
    segments: usize,
    hint: &mut Option<usize>,
) -> Result<f64> {
    certified_general_tessellation_deviation_impl(model, segments, hint, true)
}

/// [`certified_general_tessellation_deviation_with_hint`] for a caller that
/// already validated `model`, so a subdivision search does not revalidate the
/// whole B-rep for every count.
pub(crate) fn certified_general_tessellation_deviation_validated(
    model: &brep_core::Model,
    segments: usize,
    hint: &mut Option<usize>,
) -> Result<f64> {
    certified_general_tessellation_deviation_impl(model, segments, hint, false)
}

fn certified_general_tessellation_deviation_impl(
    model: &brep_core::Model,
    segments: usize,
    hint: &mut Option<usize>,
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
    let position = |index: usize| -> [f64; 3] {
        let p = &registry.mesh.positions[3 * index..3 * index + 3];
        [p[0], p[1], p[2]]
    };
    // Structural C0 refusals do not depend on the emitted vertex displacement.
    // Scanning every cell for a kink first keeps a refused chart from paying
    // for the full per-vertex and per-cell enclosures (a 32-count search used
    // to spend seconds before returning the same error). A hinted face is
    // rechecked alone: while it still kinks, no other chart can change the
    // refusal for this count.
    if let Some(hinted) = *hint {
        if hinted < model.faces.len() {
            let face = &model.faces[hinted];
            if !is_affine_plane(&face.surface, model.tolerance_mm) {
                if let Some(error) = face_kink_error(model, face, hinted, segments, &registry)? {
                    return Err(error);
                }
            }
        }
        *hint = None;
    }
    for shell in &model.shells {
        for use_ in &shell.faces {
            let face = &model.faces[use_.face];
            if is_affine_plane(&face.surface, model.tolerance_mm) {
                continue;
            }
            if let Some(error) = face_kink_error(model, face, use_.face, segments, &registry)? {
                *hint = Some(use_.face);
                return Err(error);
            }
        }
    }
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
            let Some(mesh) = rectangular_face(model, face, segments, &registry)? else {
                return Err(nurbs_core::Error::new(
                    "BREP_CERTIFIED_TESSELLATION_TRIMMED_REFUSED",
                    format!(
                        "Face {} is a trimmed curved face; certified general tessellation admits full rectangular charts only",
                        use_.face
                    ),
                ));
            };
            let columns = mesh.uv.iter().take_while(|uv| uv[1] == mesh.uv[0][1]).count();
            if columns < 2 || mesh.uv.len() % columns != 0 || mesh.uv.len() / columns < 2 {
                return Err(refuse("Rectangular face grid is malformed"));
            }
            let rows = mesh.uv.len() / columns;
            // The grid vertices need positions only; a borrowed sampler avoids
            // a full jet and a repeated surface validation per vertex.
            let sampler = nurbs_core::surface::SurfaceRefSampler::new(&face.surface)?;
            let displacement = mesh
                .uv
                .iter()
                .zip(&mesh.shared)
                .map(|(&uv, shared)| {
                    let q = match shared {
                        Some(index) => position(*index),
                        None => sampler.point(uv[0], uv[1])?,
                    };
                    nurbs_core::surface_chord_bound::point_distance(&face.surface, uv, q)
                })
                .collect::<Result<Vec<_>>>()
                .map_err(|e| refuse(format!("Face {} vertex enclosure: {}", use_.face, e.message)))?;
            for y in 0..rows - 1 {
                for x in 0..columns - 1 {
                    let a = y * columns + x;
                    let c = a + columns + 1;
                    let domain = [[mesh.uv[a][0], mesh.uv[c][0]], [mesh.uv[a][1], mesh.uv[c][1]]];
                    let flat = nurbs_core::surface_chord_bound::cell_flatness(&face.surface, domain)
                        .map_err(|e| refuse(format!("Face {} cell bound: {}", use_.face, e.message)))?;
                    let shift = [a, a + 1, c, c - 1]
                        .into_iter()
                        .map(|i| displacement[i])
                        .fold(0f64, f64::max);
                    maximum = maximum.max((flat + shift).next_up());
                }
            }
            for coedge in &model.loops[face.outer].coedges {
                covered[coedge.edge] = true;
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

/// Analytic shells keep their closed-form bounds; general NURBS faces fall
/// back to the emitted-mesh cell bound. Returns the bound and capability.
/// State carried across a subdivision search: the face whose C0 knot already
/// refused, and whether the analytic classification is known to refuse this
/// model (both are count-independent properties).
#[derive(Default)]
pub struct CertifiedSearchState {
    pub kink_face: Option<usize>,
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
    let general = if model_validated {
        certified_general_tessellation_deviation_validated(model, segments, &mut state.kink_face)
    } else {
        certified_general_tessellation_deviation_with_hint(model, segments, &mut state.kink_face)
    };
    general.map(|bound| (bound, GENERAL_TESSELLATION_CAPABILITY))
}
