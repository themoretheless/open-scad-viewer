//! Boundary integrals with explicit width targets. The reported audit keeps
//! topology checks distinct from global self-intersection coverage.
use brep_core::{Model, analysis::boundary_mass_bounds};
use bridge_codec::{Result, Value, field, json, take_field};
use nurbs_core::{
    curve::Curve,
    trimmed_moments::{Patch, integrate},
};

pub(super) fn surface(mut v: Value) -> Result<Value> {
    let s = take_field(&mut v, "surface")?;
    let loops: Vec<Vec<Curve>> = take_field(&mut v, "loops")?;
    let patch = Patch {
        surface: &s,
        loops: loops.iter().map(|w| w.iter().collect()).collect(),
        reversed: field(&v, "reversed")?,
    };
    let origin = field(&v, "origin")?;
    let report = integrate(
        &[patch],
        origin,
        field(&v, "absoluteWidths")?,
        field(&v, "maxCells")?,
    )?;
    Ok(json!({
        "origin":origin,"areaMm2":report.area,"signedVolumeFluxMm3":report.volume,
        "firstMomentFluxMm4":report.first,"secondMomentFluxMm5":report.second,
        "withinTolerance":report.within_tolerance,"cells":report.cells,
        "strips":report.strips,"exactWork":report.exact_work,
    }))
}
pub(super) fn extract(mut v: Value) -> Result<Value> {
    let m: Model = take_field(&mut v, "model")?;
    if v.get("bodyIndices").is_some() {
        let indices: Vec<usize> = field(&v, "bodyIndices")?;
        let parts = indices
            .into_iter()
            .map(|index| m.isolated_body(index))
            .collect::<Result<Vec<_>>>()?;
        return Ok(json!({"models":parts}));
    }
    let part = m.isolated_body(field(&v, "bodyIndex")?)?;
    Ok(json!({"model":part}))
}
pub(super) fn bounds(mut v: Value) -> Result<Value> {
    let m: Model = take_field(&mut v, "model")?;
    let r = boundary_mass_bounds(&m, field(&v, "relativeWidth")?, field(&v, "maxCells")?)?;
    Ok(json!({
        "surfaceAreaMm2":r.surface_area_mm2, "signedVolumeMm3":r.volume_mm3,
        "centroid":r.centroid,"inertiaMm5":r.inertia_mm5, "scaleMm":r.scale_mm,
        "withinTolerance":r.within_tolerance, "cells":r.cells,"strips":r.strips,
        "exactWork":r.exact_work,"joints":r.joints,"widestJointMm":r.widest_joint_mm,"audit":{
            "ok":r.audit.ok,"bodyCount":r.audit.body_count,"shellCount":r.audit.shell_count,
            "selfIntersectionComplete":r.audit.self_intersection_complete,
            "selfIntersectionPairsChecked":r.audit.self_intersection_pairs_checked,
            "selfIntersectionPairsCandidate":r.audit.self_intersection_pairs_candidate
        }
    }))
}
