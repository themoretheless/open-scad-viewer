//! Faces that give way to one new face for every hole that they leave.
use super::*;
use brep_core::direct_edit::{FillJoin, FillOptions, FilledHole, reface};
use std::collections::BTreeSet;

/// Largest angle that a face may keep to its neighbours and still count as smooth.
const ANGLE: f64 = 0.01;
/// Tolerance that a model may take on for a face that does not come closer.
const TOLERANCE: f64 = 1e-4;

pub(crate) fn options(v: &Value) -> Result<FillOptions> {
    let join = match v["join"].as_str() {
        Some("best") => FillJoin::Best,
        Some("smooth") => FillJoin::Smooth,
        Some("sharp") => FillJoin::Sharp,
        _ => return Err(input("Choose best, smooth or sharp")),
    };
    Ok(FillOptions {
        join,
        max_angle_rad: ANGLE,
        max_tolerance_mm: TOLERANCE,
    })
}

pub(super) fn plan(op: &Value, ids: &[String]) -> Result<()> {
    options(op)?;
    named(ids)
}

/// Faces in a saved step.
pub(super) fn named(ids: &[String]) -> Result<()> {
    let distinct = ids.iter().collect::<BTreeSet<_>>().len() == ids.len();
    if !(1..=64).contains(&ids.len()) || !distinct || ids.iter().any(|name| !name.starts_with("f:"))
    {
        return Err(input("Choose 1 to 64 distinct face identities"));
    }
    Ok(())
}

pub(crate) fn filled(list: &[FilledHole]) -> Value {
    let row = |f: &FilledHole| {
        json!({"faceId":f.face.to_string(),"sides":f.edges.len(),"smooth":f.smooth,
            "offMm":f.off_mm,"angleDeg":f.angle_rad.map(f64::to_degrees)})
    };
    json!(list.iter().map(row).collect::<Vec<_>>())
}

pub(super) fn execute(m: &Model, v: &Value, b: &Budget) -> Result<(Model, Value)> {
    let faces: BTreeSet<usize> = grid::indices(m, v)?.into_iter().collect();
    let r = reface(m, &faces, options(v)?, b)?;
    let report = json!({"filled":filled(&r.filled),"toleranceMm":r.tolerance_mm});
    Ok((r.model, report))
}
