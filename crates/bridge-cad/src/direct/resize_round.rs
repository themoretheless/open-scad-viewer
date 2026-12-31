//! Another radius for rounds that the body has already.
use super::*;
use brep_core::direct_edit::resize_rounds;

/// The radius, none for sharp edges, and whether rounds behind balls change too.
fn options(v: &Value) -> Result<(Option<f64>, bool)> {
    let radius: f64 = field(v, "radiusMm")?;
    if !radius.is_finite() || !(0. ..=1e6).contains(&radius) {
        return Err(input("The radius must be zero or a positive length"));
    }
    Ok(((radius > 0.).then_some(radius), field(v, "connected")?))
}

pub(super) fn plan(op: &Value, ids: &[String]) -> Result<()> {
    options(op)?;
    reface::named(ids)
}

pub(super) fn execute(m: &Model, v: &Value, b: &Budget) -> Result<(Model, Value)> {
    let (radius, connected) = options(v)?;
    let r = resize_rounds(m, &grid::indices(m, v)?, radius, connected, b)?;
    let report = json!({"roundedEdges":r.edges,"keptEdges":r.kept_edges,"oldRadiiMm":r.radius_mm});
    Ok((r.model, report))
}
