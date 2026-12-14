//! Spline definitions may omit periodic flags. Reject unknown keys before the
//! shared typed decoder, which otherwise ignores unrecognized properties.
use bridge_codec::{Result, Value, input};

pub(super) const CURVE: &[&str] = &["degree", "knots", "controlPoints", "weights", "periodic"];
pub(super) const SURFACE: &[&str] = &[
    "degreeU",
    "degreeV",
    "knotsU",
    "knotsV",
    "controlPoints",
    "weights",
    "periodicU",
    "periodicV",
];

pub(super) fn only(obj: &Value, keys: &[&str]) -> Result<()> {
    if !obj
        .as_object()
        .is_some_and(|o| o.keys().all(|k| keys.contains(&k.as_str())))
    {
        return Err(input("Unexpected field in spline request or definition"));
    }
    Ok(())
}
