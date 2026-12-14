//! Edit one retained flank. The recipe is checked against the complete
//! local stock by the core, including any earlier pole displacements.
use super::*;
use brep_core::{
    GearSpec,
    gear::{ToothEdit, edit_gear_tooth},
};

pub(super) const KEYS: &[&str] = &[
    "kind",
    "gear",
    "sector",
    "flank",
    "pole",
    "offsetMm",
    "preserveTangents",
];

pub(super) fn plan(v: &Value) -> Result<(GearSpec, ToothEdit)> {
    let gear = crate::bore::gear_spec(&v["gear"])?;
    let edit = ToothEdit {
        sector: field(v, "sector")?,
        flank: field(v, "flank")?,
        pole: field(v, "pole")?,
        offset_mm: field(v, "offsetMm")?,
        preserve_tangents: field(v, "preserveTangents")?,
    };
    if !(3..=256).contains(&gear.teeth)
        || edit.sector >= gear.teeth
        || edit.flank > 1
        || !(1..=254).contains(&edit.pole)
        || edit.offset_mm == [0., 0.]
        || !edit.offset_mm.into_iter().all(f64::is_finite)
        || (edit.preserve_tangents && edit.pole == 1)
    {
        return Err(input(
            "Choose an in-range tooth, flank and interior pole with a nonzero displacement",
        ));
    }
    Ok((gear, edit))
}
pub(super) fn execute(m: &Model, v: &Value) -> Result<(Model, Value)> {
    let (gear, edit) = plan(v)?;
    let r = edit_gear_tooth(m, &gear, edit)?;
    let report = json!({
        "capability":"gear-flank-control",
        "bottomEdgeId":r.model.1.edges[r.bottom_edge].to_string(),
        "controlBeforeMm":r.control_before,"controlAfterMm":r.control_after,
        "tangentControlsPreserved":r.tangent_controls_preserved,
        "piecesPerSector":r.pieces_per_sector,"residualBytesBefore":r.residual_bytes_before,
        "residualBytesAfter":r.residual_bytes_after,
        "winding":r.winding,"radialRangesMm":r.radial_ranges,
        "nominalInvoluteCertified":false,
    });
    Ok((r.model, report))
}
