use crate::*;
use nurbs_core::{curve::Curve, involute::LosslessSectorPattern};

pub(super) fn profile(v: &Value) -> Result<Value> {
    let mut curves: Vec<Curve> = field(v, "curves")?;
    let width: usize = field(v, "pieces_per_sector")?;
    if curves.len() > 256 || width == 0 || width >= curves.len() {
        return Err(input(
            "Expected source sectors and one complete replacement",
        ));
    }
    let mut companions: Vec<Vec<Curve>> = field(v, "loops")?;
    let spatial = curves[0]
        .control_points
        .first()
        .is_some_and(|p| p.len() == 3);
    for curve in curves.iter_mut().chain(companions.iter_mut().flatten()) {
        curve.validate()?;
        for pole in &mut curve.control_points {
            match pole.as_slice() {
                [_, _] => {}
                [_, _, z] if *z == 0. => pole.truncate(2),
                _ => return Err(input("Profile edits require XY-plane curves")),
            }
        }
    }
    let (source, replacement) = curves.split_at(curves.len() - width);
    let index = field(v, "sector_index")?;
    let mut packed = LosslessSectorPattern::encode_bidirectional(source, width)?;
    let verified = brep_core::profile_certificate::replace_certified_profile_sector(
        &mut packed,
        index,
        replacement,
        &companions,
        field(v, "tolerance_mm")?,
    )?;
    let sector = packed.sector(index)?;
    let piece: usize = field(v, "piece")?;
    let mut curve = sector
        .get(piece)
        .ok_or_else(|| input("Invalid profile piece"))?
        .clone();
    if spatial {
        for pole in &mut curve.control_points {
            pole.push(0.);
        }
    }
    Ok(
        json!({"curve":curve,"nestingDepth":verified.nesting_depth(),"spans":verified.spans(),"pieces":verified.pieces()}),
    )
}

pub(super) fn gear(v: &Value, spec: &brep_core::GearSpec) -> Result<Value> {
    use brep_core::gear::{ToothEdit, gear_with_tooth_edit};
    let edit = ToothEdit {
        sector: field(v, "sector_index")?,
        flank: field(v, "flank_index")?,
        pole: field(v, "pole_index")?,
        offset_mm: [field(v, "offset_x_mm")?, field(v, "offset_y_mm")?],
        preserve_tangents: false,
    };
    let r = gear_with_tooth_edit(spec, edit, field(v, "tolerance_mm")?)?;
    let step = if v["op"].as_str() == Some("edited_gear_step") {
        Some(cad_step::export_step_v9(&r.model)?.0)
    } else {
        None
    };
    Ok(
        json!({"model":r.model,"step":step,"controlBefore":r.control_before,"controlAfter":r.control_after,
        "winding":r.winding,"radialRanges":r.radial_ranges,"teeth":spec.teeth}),
    )
}
