//! One validated cut plan is used for direct edits, saved steps, and the
//! workbench. No display triangles participate in admission or placement.
use super::*;
use brep_core::prism_lightening::{LighteningPlan, lighten};
pub(super) const KEYS: &[&str] = &[
    "kind",
    "axis",
    "pattern",
    "cellMm",
    "ribMm",
    "rimMm",
    "bottomMm",
    "topMm",
    "lineWidthMm",
    "perimeters",
    "seed",
    "jitter",
];

pub(super) fn plan(v: &Value) -> Result<LighteningPlan> {
    let axis = match v["axis"].as_str() {
        Some("x") => 0,
        Some("y") => 1,
        Some("z") => 2,
        _ => return Err(input("Choose X, Y or Z for lightening")),
    };
    let seed: f64 = field(v, "seed")?;
    let perimeters: f64 = field(v, "perimeters")?;
    if seed.fract() != 0.
        || seed.abs() > 9_007_199_254_740_991.
        || perimeters.fract() != 0.
        || !(1. ..=8.).contains(&perimeters)
    {
        return Err(input("Use an integer seed and one to eight print lines"));
    }
    let out = LighteningPlan {
        pattern: field(v, "pattern")?,
        axis,
        cell_mm: field(v, "cellMm")?,
        rib_mm: field(v, "ribMm")?,
        rim_mm: field(v, "rimMm")?,
        bottom_mm: field(v, "bottomMm")?,
        top_mm: field(v, "topMm")?,
        seed: seed as i64,
        jitter: field(v, "jitter")?,
        line_width_mm: field(v, "lineWidthMm")?,
        perimeters: perimeters as usize,
    };
    out.validate()?;
    Ok(out)
}
pub(super) fn execute(m: &Model, v: &Value) -> Result<(Model, Value)> {
    let p = plan(v)?;
    let cut = lighten(m, &p)?;
    let report = json!({"capability":"exact-prismatic-lightening/1",
        "cutCount":cut.cut_count, "skipped":cut.skipped,"closedCavities":cut.closed_cavities,
        "through":cut.through,"depthMm":cut.depth_mm, "removedMm3":cut.removed_mm3,
        "addedAreaMm2":cut.added_area_mm2,"volumeBeforeMm3":cut.volume_before_mm3,"volumeAfterMm3":cut.volume_after_mm3,
        "capFaceIds":ids(&cut.model,&cut.caps)
    });
    Ok((cut.model, report))
}
