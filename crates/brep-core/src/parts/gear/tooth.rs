//! Edit the retained flank rather than tessellation vertices. A nominal
//! specification alone is never sufficient evidence of the input shape.
use super::*;
use nurbs_core::involute::LosslessSectorPattern;

fn invalid(message: &str) -> Error {
    Error::new("BREP_GEAR_TOOTH_REFUSED", message)
}

#[derive(Clone, Copy, Debug)]
pub struct ToothEdit {
    /// Zero-based tooth in the stored winding order.
    pub sector: usize,
    /// Zero-based involute flank in this tooth.
    pub flank: usize,
    /// Interior control point in the complete B-spline flank.
    pub pole: usize,
    pub offset_mm: [f64; 2],
    /// Retain the endpoint jets that determine tangency to adjacent pieces.
    pub preserve_tangents: bool,
}

pub struct EditedTooth {
    pub model: Model,
    pub bottom_edge: usize,
    pub control_before: [f64; 2],
    pub control_after: [f64; 2],
    pub tangent_controls_preserved: bool,
    pub pieces_per_sector: usize,
    pub residual_bytes_before: usize,
    pub residual_bytes_after: usize,
    pub winding: Vec<i32>,
    pub radial_ranges: Vec<[f64; 2]>,
}

// The first level in a retained gear is the unrotated z=0 section.
// Only interior poles on involute flanks may differ from the original
// recipe. This also admits an earlier tooth edit at another sector.
fn recover(m: &Model, spec: &GearSpec) -> Result<Vec<Vec<Curve>>> {
    let (mut wires, geometry) = profile_with_report(spec)?;
    let mut index = 0;
    let mut changed = false;
    for (k, ring) in wires.iter_mut().enumerate() {
        for c in ring {
            let edge = m
                .edges
                .get(index)
                .ok_or_else(|| invalid("Missing gear base edge"))?;
            index += 1;
            if k == usize::from(spec.internal) && c.degree > 2 {
                let n = c.control_points.len();
                if edge.curve.control_points.len() != n {
                    return Err(invalid("Inconsistent gear flank control count"));
                }
                for i in 1..n - 1 {
                    let point = &edge.curve.control_points[i];
                    if point.len() != 3 || point[2] != 0. {
                        return Err(invalid("Expected an unplaced XY gear section"));
                    }
                    changed |= c.control_points[i] != point[..2];
                    c.control_points[i].copy_from_slice(&point[..2]);
                }
            }
        }
    }
    // Check the complete carrier net, seams, caps, trims and orientations,
    // even on faces unrelated to the selected tooth.
    let rebuilt =
        super::gear_with_report::build_profile_body(&wires, spec, geometry.pitch_radius)?.0;
    if rebuilt.0 != m.0 {
        return Err(invalid(
            "The complete body does not match this gear and its saved flank edits",
        ));
    }
    if changed {
        let index = usize::from(spec.internal);
        profile_embedding::embedded_profile(
            &wires,
            spec.teeth,
            wires[index].len() / spec.teeth,
            index,
            m.tolerance_mm,
            ProfileEmbeddingLimits::default(),
        )?;
    }
    Ok(wires)
}

/// Rebuild a local spur, helical or herringbone gear. The embedding proof
/// covers the edited planar profile. It makes no new claim of nominal
/// involute accuracy or rolling contact of the modified flank.
pub fn edit_gear_tooth(m: &Model, spec: &GearSpec, edit: ToothEdit) -> Result<EditedTooth> {
    m.validate()?;
    rebuild(Some(m), spec, edit, m.tolerance_mm)
}

/// Edit a newly generated gear, using the same checks as a retained edit.
pub fn gear_with_tooth_edit(
    spec: &GearSpec,
    edit: ToothEdit,
    tolerance: f64,
) -> Result<EditedTooth> {
    rebuild(None, spec, edit, tolerance)
}

fn rebuild(
    source: Option<&Model>,
    spec: &GearSpec,
    edit: ToothEdit,
    tolerance: f64,
) -> Result<EditedTooth> {
    if edit.sector >= spec.teeth
        || edit.flank >= 2
        || !edit.offset_mm.into_iter().all(f64::is_finite)
        || edit.offset_mm == [0., 0.]
    {
        return Err(invalid(
            "Select a gear tooth, flank and a nonzero XY displacement",
        ));
    }
    let wires = match source {
        Some(m) => recover(m, spec)?,
        None => profile_with_report(spec)?.0,
    };
    let index = usize::from(spec.internal);
    let width = wires[index].len() / spec.teeth;
    let mut packed = LosslessSectorPattern::encode_bidirectional(&wires[index], width)?;
    let residual_bytes_before = packed.residual_bytes();
    let mut sector = packed.sector(edit.sector)?;
    let (piece, curve) = sector
        .iter_mut()
        .enumerate()
        .filter(|(_, c)| c.degree > 2)
        .nth(edit.flank)
        .ok_or_else(|| invalid("Missing gear flank"))?;
    let count = curve.control_points.len();
    if edit.pole == 0 || edit.pole >= count - 1 {
        return Err(invalid(
            "Only interior control points may move on a gear flank",
        ));
    }
    let tangent_controls_preserved = edit.pole > 1 && edit.pole < count - 2;
    if edit.preserve_tangents && !tangent_controls_preserved {
        return Err(invalid(
            "Moving this pole would change a gear flank endpoint tangent",
        ));
    }
    let pole = &mut curve.control_points[edit.pole];
    let control_before = [pole[0], pole[1]];
    let control_after: [f64; 2] = std::array::from_fn(|i| control_before[i] + edit.offset_mm[i]);
    if !control_after.into_iter().all(f64::is_finite) || control_before == control_after {
        return Err(invalid("Unrepresentable gear control displacement"));
    }
    pole.copy_from_slice(&control_after);
    let companion = wires.get(1 - index).map(Vec::as_slice);
    let verified = replace_verified_gear_sector(
        &mut packed,
        edit.sector,
        &sector,
        spec.internal,
        companion,
        tolerance,
        ProfileEmbeddingLimits::default(),
    )?;
    let mut model = gear_from_verified_profile(&verified, spec)?;
    let bottom_edge = if spec.internal { wires[0].len() } else { 0 } + edit.sector * width + piece;
    if let Some(m) = source {
        // Geometry changes in place. Keep the original names only when every
        // topological position still has its original incidence.
        if model.vertices != m.vertices
            || model.faces.len() != m.faces.len()
            || model.edges.len() != m.edges.len()
            || model.loops.len() != m.loops.len()
            || model
                .edges
                .iter()
                .zip(&m.edges)
                .any(|(a, b)| a.vertices != b.vertices || a.degenerate != b.degenerate)
            || model
                .faces
                .iter()
                .zip(&m.faces)
                .any(|(a, b)| a.outer != b.outer || a.holes != b.holes)
            || model.loops.iter().zip(&m.loops).any(|(a, b)| {
                a.coedges.len() != b.coedges.len()
                    || a.coedges
                        .iter()
                        .zip(&b.coedges)
                        .any(|(x, y)| x.edge != y.edge || x.reversed != y.reversed)
            })
            || model.shells != m.shells
            || model.bodies != m.bodies
        {
            return Err(invalid("Flank edit changed gear topology"));
        }
        model.1 = m.1.clone();
    }
    model.validate()?;
    Ok(EditedTooth {
        model,
        bottom_edge,
        control_before,
        control_after,
        tangent_controls_preserved,
        pieces_per_sector: width,
        residual_bytes_before,
        residual_bytes_after: packed.residual_bytes(),
        winding: verified.winding().to_vec(),
        radial_ranges: verified.radial_ranges().to_vec(),
    })
}
