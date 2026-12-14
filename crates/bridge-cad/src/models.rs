use brep_core::{
    Model,
    boolean_robustness::{SheetBooleanSemantics as Mode, boolean_with_sheet_semantics},
    defects::DefectBudget,
    healing::{SurfaceExtensionBudget, extend_surface_seams},
    retained_uv_boolean::build_uv_region_sheet,
    same_surface_uv_boolean::{SameSurfaceUvLimits, UvRegion},
    sheet_boolean::split_sheet_by_solid,
};
use bridge_codec::{Result, Value, array_field, field, input, json, take_field};

pub(super) fn cuboid(v: &Value) -> Result<Value> {
    let model = brep_core::cuboid(field(v, "min")?, field(v, "max")?)?;
    Ok(json!({"model":model}))
}

pub(super) fn sheet(v: &Value) -> Result<Value> {
    let surface = field(v, "surface")?;
    let regions = regions(v)?;
    let limits = SameSurfaceUvLimits::default();
    let model = build_uv_region_sheet(
        &surface,
        &regions,
        field(v, "reversed")?,
        field(v, "toleranceMm")?,
        limits,
    )?;
    Ok(json!({"model":model}))
}

pub(super) fn boolean(mut v: Value) -> Result<Value> {
    let a: Model = take_field(&mut v, "first")?;
    let b: Model = take_field(&mut v, "second")?;
    let mode = match v["operation"].as_str() {
        Some("splitSheetBySolid") => {
            let result = split_sheet_by_solid(&a, &b)?;
            return Ok(
                json!({"inside":result.inside,"outside":result.outside,"curves":result.curves}),
            );
        }
        Some("trimSolidBySheet") => Mode::TrimSolidBySheet,
        Some("trimSheetBySolid") => Mode::TrimSheetBySolid,
        Some("subtractSheetBySolid") => Mode::SubtractSheetBySolid,
        Some("sheetIntersection") => Mode::RegularizedSheetIntersection,
        Some("sheetUnion") => Mode::SewnSheetUnion,
        Some("sheetDifference") => Mode::RegularizedSheetDifference,
        _ => return Err(input("Unknown sheet Boolean operation")),
    };
    let model = boolean_with_sheet_semantics(&a, &b, mode)?;
    Ok(json!({"model":model}))
}

pub(super) fn heal(mut v: Value) -> Result<Value> {
    let model = take_field(&mut v, "model")?;
    let budget = SurfaceExtensionBudget {
        defects: DefectBudget {
            max_cells: field(&v, "maxCells")?,
            ..DefectBudget::default()
        },
        extension_cap_mm: field(&v, "extensionCapMm")?,
        sewing_tolerance_mm: field(&v, "sewingToleranceMm")?,
        samples_per_use: field(&v, "samplesPerUse")?,
        max_candidates: field(&v, "maxCandidates")?,
    };
    let run = extend_surface_seams(&model, budget)?;
    Ok(json!({"model":run.model,"report":run.report}))
}

pub(super) fn validate(mut v: Value) -> Result<Value> {
    let model: Model = take_field(&mut v, "model")?;
    let max_cells = field(&v, "maxCells")?;
    let report = model.validate_continuous(max_cells)?;
    if !field::<bool>(&v, "massProperties")? {
        return Ok(json!({"report":report}));
    }
    let m = brep_core::analysis::mass_properties(&model, field(&v, "tolerance")?, max_cells)?;
    Ok(
        json!({"report":report,"massProperties":{"surfaceAreaMm2":m.surface_area_mm2,
        "signedVolumeMm3":m.signed_volume_mm3,"centroid":m.centroid,"inertiaMm5":m.inertia_mm5,
        "areaErrorEstimateMm2":m.area_error_estimate_mm2,"volumeErrorEstimateMm3":m.volume_error_estimate_mm3,
        "evaluations":m.evaluations}}),
    )
}

pub(super) fn regions(v: &Value) -> Result<Vec<UvRegion>> {
    let mut regions = Vec::new();
    let limits = SameSurfaceUvLimits::default();
    let mut remaining = limits.max_segments;
    for region in array_field(v, "regions")? {
        let outer: Vec<[f64; 2]> = field(region, "outer")?;
        let holes: Vec<Vec<[f64; 2]>> = field(region, "holes")?;
        for points in std::iter::once(&outer).chain(&holes) {
            remaining = remaining
                .checked_sub(points.len())
                .ok_or_else(|| input("UV sheet segment limit exceeded"))?;
        }
        regions.push(UvRegion { outer, holes });
    }
    if regions.is_empty() {
        return Err(input("Expected at least one UV region"));
    }
    Ok(regions)
}
