//! A drilled hole as a saved step. It keeps its face and sizes, so it is drilled again when an earlier
//! step moves the face or changes the thickness, and its sizes can be revised.
use super::*;
use brep_core::drilled_hole::{DrilledHole, HoleHead, drill_face};
pub(super) const KEYS: &[&str] = &[
    "kind",
    "face",
    "centerMm",
    "diameterMm",
    "through",
    "depthMm",
    "head",
    "headDiameterMm",
    "headDepthMm",
    "headAngleDeg",
    "pointAngleDeg",
];

/// Height of a cone that spans `width` on each side of its axis; zero for a flat 180 degrees.
fn cone_height(v: &Value, key: &str, width: f64, most: f64) -> Result<f64> {
    let angle: f64 = field(v, key)?;
    if !(30. ..=most).contains(&angle) {
        return Err(input("The cone angle of a hole is out of range"));
    }
    Ok(if angle == 180. { 0. } else { width / (angle / 2.).to_radians().tan() })
}

pub(super) fn plan(v: &Value) -> Result<(DrilledHole, bool)> {
    let through: bool = field(v, "through")?;
    let [diameter, depth, head_diameter, head_depth] =
        [field(v, "diameterMm")?, field(v, "depthMm")?, field(v, "headDiameterMm")?, field::<f64>(v, "headDepthMm")?];
    if [diameter, depth, head_diameter, head_depth].iter().any(|x| !(x.is_finite() && *x > 0. && *x <= 2e6)) {
        return Err(input("The sizes of a hole must be positive"));
    }
    let sink = cone_height(v, "headAngleDeg", (head_diameter - diameter) / 2., 150.)?;
    let head = match v["head"].as_str() {
        Some("none") => None,
        Some("counterbore") => Some(HoleHead::Counterbore { diameter: head_diameter, depth: head_depth }),
        Some("countersink") => Some(HoleHead::Countersink { diameter: head_diameter, depth: sink }),
        _ => return Err(input("Choose a hole without a head, with a counterbore or with a countersink")),
    };
    let point = cone_height(v, "pointAngleDeg", diameter / 2., 180.)?;
    Ok((DrilledHole { diameter, depth, head, point }, through))
}

pub(super) fn execute(m: &Model, v: &Value) -> Result<(Model, Value)> {
    let (hole, through) = plan(v)?;
    let next = drill_face(m, bind(&m.1.faces, &v["face"])?, field(v, "centerMm")?, hole, through)?;
    let volume = |m: &Model| Ok::<f64, bridge_codec::Error>(brep_core::analysis::mass_properties(m, 1e-7, 2_000_000)?.signed_volume_mm3);
    let (before, after) = (volume(m)?, volume(&next)?);
    let report = json!({"capability":"exact-drilled-hole/1","through":through,"removedMm3":before - after,
        "volumeBeforeMm3":before,"volumeAfterMm3":after});
    Ok((next, report))
}
