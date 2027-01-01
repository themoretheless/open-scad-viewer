//! Flat solids of a coarse file that are thin beside their tolerance. The flat Booleans tell
//! points apart from a few tolerances on and look for material up to 64 of them away from a
//! face, so a thin wall would vanish. Such solids are cut at the accuracy that they really have.
use super::*;

/// Faces nearer to one another than this many tolerances are taken for thin.
const THIN: f64 = 200.;
/// Faces of the two solids nearer than this many tolerances lie on one plane.
const TOGETHER: f64 = 8.;
const FINEST_MM: f64 = 1e-7;

/// The Boolean of two flat solids, at a finer tolerance than theirs where that is needed.
pub(super) fn boolean(
    a: &Model,
    b: &Model,
    operation: &str,
    cut: impl Fn(&Model, &Model, &str) -> Result<Model>,
) -> Result<Model> {
    let finer = || at_finer_tolerance(a, b, operation, &cut);
    if !is_thin(a, b) {
        return match cut(a, b, operation) {
            // Turned walls may ask for more accuracy than the solids state, and mostly have it.
            Err(error) => finer().ok_or(error),
            // The solids overlap by more than their tolerance, which is too little to be seen.
            Ok(result) if result.bodies.is_empty() && walls_apart(a, b, 1., TOGETHER) => {
                Ok(finer().unwrap_or(result))
            }
            result => result,
        };
    }
    if let Some(result) = finer() {
        // Solids that touch within their tolerance are one.
        if operation == "union"
            && walls_apart(a, b, 0., 1.)
            && let Ok(joined) = cut(a, b, operation)
            && joined.bodies.len() < result.bodies.len()
            && let (Some(all), Some(parts)) = (volume(&joined), volume(&result))
            && all >= parts * (1. - 1e-9)
        {
            return Ok(joined);
        }
        return Ok(result);
    }
    let result = cut(a, b, operation)?;
    // At this tolerance nothing left may only mean that the rest is too thin to be seen.
    if result.bodies.is_empty() {
        return Err(unsupported(
            "The solids are too thin for their tolerance to tell what is left of them",
        ));
    }
    Ok(result)
}

fn volume(model: &Model) -> Option<f64> {
    crate::analysis::mass_properties(model, 1e-9, 1_000_000)
        .ok()
        .map(|own| own.signed_volume_mm3)
}

/// Whether parallel faces of the two solids are between `least` and `most` tolerances apart.
fn walls_apart(a: &Model, b: &Model, least: f64, most: f64) -> bool {
    let tolerance = a.tolerance_mm.max(b.tolerance_mm);
    let (Ok(own), Ok(others)) = (planes(a), planes(b)) else {
        return false;
    };
    own.iter().any(|p| {
        others.iter().any(|q| {
            let along = dot(p.normal, q.normal);
            let apart = (p.offset - along.signum() * q.offset).abs();
            along.abs() > 1. - 1e-9 && apart > least * tolerance && apart <= most * tolerance
        })
    })
}

fn planes(model: &Model) -> Result<Vec<Plane>> {
    (0..model.faces.len())
        .map(|face| face_plane(model, face))
        .collect()
}

/// The Boolean at the finest tolerance below their own at which both solids are sound.
fn at_finer_tolerance(
    a: &Model,
    b: &Model,
    operation: &str,
    cut: &impl Fn(&Model, &Model, &str) -> Result<Model>,
) -> Option<Model> {
    let coarse = a.tolerance_mm.max(b.tolerance_mm);
    let mut fine = FINEST_MM;
    while fine < coarse {
        let at = |model: &Model| {
            let mut model = model.clone();
            model.tolerance_mm = fine;
            model.validate().is_ok().then_some(model)
        };
        if let (Some(a), Some(b)) = (at(a), at(b))
            && let Ok(mut result) = cut(&a, &b, operation)
        {
            // The tolerance of the solids, where the result is not too thin for it.
            result.tolerance_mm = coarse;
            if result.validate().is_err() {
                result.tolerance_mm = fine;
            }
            return Some(result);
        }
        fine *= 10.;
    }
    None
}

/// Whether parts of the solids are too thin to be cut at their own tolerance.
fn is_thin(a: &Model, b: &Model) -> bool {
    let tolerance = a.tolerance_mm.max(b.tolerance_mm);
    if tolerance <= FINEST_MM {
        return false;
    }
    let (Ok(mut all), Ok(others)) = (planes(a), planes(b)) else {
        return false;
    };
    let own = all.len();
    all.extend(others);
    let short = [a, b].iter().any(|model| {
        model.edges.iter().any(|edge| {
            let [p, q] = edge.vertices.map(|v| model.vertices[v].point);
            norm(sub(p, q)) < THIN * tolerance
        })
    });
    short
        || all.iter().enumerate().any(|(i, p)| {
            all[i + 1..].iter().enumerate().any(|(k, q)| {
                let along = dot(p.normal, q.normal);
                let apart = (p.offset - along.signum() * q.offset).abs();
                let one_solid = (i < own) == (i + 1 + k < own);
                let least = if one_solid { 1e-3 } else { TOGETHER };
                along.abs() > 1. - 1e-9 && apart > least * tolerance && apart < THIN * tolerance
            })
        })
}
