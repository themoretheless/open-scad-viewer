//! Solid miter offsets and authored patch thickness are distinct contracts.
use bridge_codec::{Result, Value, encode, field, input, json, require_exact_fields};

pub(super) fn miter(mut v: Value) -> Result<Value> {
    require_exact_fields(
        &v,
        &[
            "op",
            "model",
            "openings",
            "thicknessMm",
            "direction",
            "maxCells",
        ],
        "Miter shell",
    )?;
    let source = super::solids::operand(&mut v, "model")?;
    let direction = v["direction"]
        .as_str()
        .ok_or_else(|| input("Choose inward or outward"))?;
    encode(brep_core::miter_shell(
        &source,
        &field::<Vec<usize>>(&v, "openings")?,
        field(&v, "thicknessMm")?,
        direction,
        field(&v, "maxCells")?,
    )?)
}

fn embedding(proof: &nurbs_core::surface_offset::RuledVolumeReport) -> Value {
    json!({
        "orientation":proof.orientation,
        "cells":proof.cells,
        "unresolvedCell":proof.unresolved_cell
    })
}

pub(super) fn volume(v: &Value) -> Result<Value> {
    require_exact_fields(v, &["op", "surface", "cap", "maxCells"], "Ruled volume")?;
    Ok(embedding(
        &nurbs_core::surface_offset::inspect_ruled_volume(
            &field(v, "surface")?,
            &field(v, "cap")?,
            field(v, "maxCells")?,
        )?,
    ))
}

pub(super) fn thicken(v: &Value) -> Result<Value> {
    use brep_core::shell_thickness::{
        Limits, thicken_patch, thicken_patch_certified, thicken_patch_with_cap,
    };
    let mut fields = vec![
        "op",
        "surface",
        "cap",
        "normalToleranceMm",
        "thicknessMm",
        "toleranceMm",
        "maxCells",
        "maxExactWork",
    ];
    let require_solid = if v.get("requireSolid").is_some() {
        fields.push("requireSolid");
        field::<bool>(v, "requireSolid")?
    } else {
        false
    };
    require_exact_fields(v, &fields, "NURBS skin")?;
    let max_cells: usize = field(v, "maxCells")?;
    let exact_work: u64 = field(v, "maxExactWork")?;
    if !(1..=100_000).contains(&max_cells) || !(1..=1_000_000).contains(&exact_work) {
        return Err(input("Invalid patch thickness work budget"));
    }
    let source = field(v, "surface")?;
    let d = field(v, "thicknessMm")?;
    let tolerance = field(v, "toleranceMm")?;
    let limits = Limits {
        regularity_cells: max_cells,
        agreement_cells: max_cells,
        exact_work,
    };
    let report = if require_solid {
        if v["normalToleranceMm"].is_null() {
            return Err(input("An embedded solid needs a normal error tolerance"));
        }
        brep_core::shell_thickness::thicken_patch_solid(
            &source,
            field::<Option<nurbs_core::surface::Surface>>(v, "cap")?.as_ref(),
            d,
            field(v, "normalToleranceMm")?,
            max_cells,
            tolerance,
            limits,
        )?
    } else {
        match (v["normalToleranceMm"].is_null(), v["cap"].is_null()) {
            (true, false) => return Err(input("An authored cap needs a normal error tolerance")),
            (true, true) => thicken_patch(&source, d, tolerance, limits)?,
            (false, true) => thicken_patch_certified(
                &source,
                d,
                field(v, "normalToleranceMm")?,
                max_cells,
                tolerance,
                limits,
            )?,
            (false, false) => thicken_patch_with_cap(
                &source,
                &field(v, "cap")?,
                d,
                field(v, "normalToleranceMm")?,
                max_cells,
                tolerance,
                limits,
            )?,
        }
    };
    let mut result = json!({
        "model":report.model,
        "stop":format!("{:?}",report.stop),
        "maxSampledThicknessDeviationMm":report.max_sampled_thickness_deviation,
        "continuousThicknessErrorUpperMm":report.continuous_thickness_error_upper,
        "roundingInclusiveThicknessCertified":report.rounding_inclusive_thickness_certified,
        "offsetFallbackReason":report.offset_fallback_reason,
        "solidGeometryCertified":report.solid_geometry_certified,
        "regularityCells":report.regularity_cells,
        "normalCells":report.normal_offset_certificate.as_ref().map_or(0,|p|p.cells),
        "agreementCells":report.agreement.as_ref().map_or(0,|p|p.cells),
        "agreementComplete":report.agreement.as_ref().is_some_and(|p|p.complete),
    });
    if require_solid {
        result["volumeEmbedding"] = report
            .embedding
            .as_ref()
            .map(embedding)
            .unwrap_or(Value::Null);
    }
    Ok(result)
}
