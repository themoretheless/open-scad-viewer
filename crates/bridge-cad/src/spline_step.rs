//! Bounded wireframe and surface sets. A set does not own any solid topology.
use bridge_codec::{
    Result, Value, array_field, encode, field, input, json, require_exact_fields, take_field,
};
use cad_step::{StepLengthUnit, StepSplineSet as Set, export_step_splines, import_step_splines};

fn report(set: &Set, scale: f64, uncertainty: Option<f64>, protocol: &str) -> Value {
    let (kind, count, poles) = match set {
        Set::Curves(c) => (
            "curves",
            c.len(),
            c.iter().map(|v| v.control_points.len()).sum::<usize>(),
        ),
        Set::Surfaces(s) => (
            "surfaces",
            s.len(),
            s.iter()
                .map(|v| v.control_points.iter().map(Vec::len).sum::<usize>())
                .sum::<usize>(),
        ),
    };
    json!({"protocol":protocol,"kind":kind,"count":count,"controlPoints":poles,"mmPerUnit":scale,"uncertaintyMm":uncertainty,"solid":false})
}

fn read(mut v: Value) -> Result<Set> {
    let key = match v["kind"].as_str() {
        Some("curves") => "curves",
        Some("surfaces") => "surfaces",
        _ => return Err(input("Choose a STEP set of curves or surfaces")),
    };
    require_exact_fields(&v, &["kind", key], "STEP spline set")?;
    let items = array_field(&v, key)?;
    if !(1..=256).contains(&items.len()) {
        return Err(input("Expected one to 256 splines"));
    }
    let allowed = if key == "curves" {
        super::spline_keys::CURVE
    } else {
        super::spline_keys::SURFACE
    };
    for item in items {
        super::spline_keys::only(item, allowed)?;
    }
    if key == "curves" {
        Ok(Set::Curves(take_field(&mut v, key)?))
    } else {
        Ok(Set::Surfaces(take_field(&mut v, key)?))
    }
}
pub(super) fn export(mut v: Value) -> Result<Value> {
    require_exact_fields(
        &v,
        &["op", "geometry", "toleranceMm", "units"],
        "STEP spline export",
    )?;
    let unit = super::exchange::step_unit(&v)?;
    let tolerance = field(&v, "toleranceMm")?;
    let set = read(take_field(&mut v, "geometry")?)?;
    let text = export_step_splines(&set, unit, tolerance)?;
    if text.len() > 4 * 1024 * 1024 {
        return Err(input("STEP spline export exceeds 4 MiB"));
    }
    let scale = match unit {
        StepLengthUnit::Millimetre => 1.,
        StepLengthUnit::Metre => 1000.,
        StepLengthUnit::Centimetre => 10.,
        StepLengthUnit::Inch => 25.4,
    };
    Ok(json!({"text":text,"report":report(&set,scale,Some(tolerance),"AP242")}))
}
pub(super) fn import(v: &Value) -> Result<Value> {
    require_exact_fields(v, &["op", "text"], "STEP spline import")?;
    let data = import_step_splines(super::exchange::text(v)?)?;
    let report = report(
        &data.geometry,
        data.millimetres_per_unit,
        data.uncertainty_mm,
        data.protocol,
    );
    let geometry = match data.geometry {
        Set::Curves(curves) => json!({"kind":"curves","curves":encode(curves)?}),
        Set::Surfaces(surfaces) => json!({"kind":"surfaces","surfaces":encode(surfaces)?}),
    };
    Ok(json!({"geometry":geometry,"basisWindows":encode(data.basis_windows)?,"report":report}))
}
