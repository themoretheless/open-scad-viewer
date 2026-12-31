//! Deviation of two surfaces part by part, both ways.
use super::*;
use crate::analysis::deviation_regions::{OneWay, both_ways};

fn one_way(way: &OneWay) -> Value {
    let regions = (way.regions.iter())
        .map(|row| {
            row.iter()
                .map(|r| json!({"above":r.above,"below":r.below,"aside":r.aside}))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    json!({"regions":regions,"largest":way.largest,"rms":way.rms,"points":way.points,
        "at":way.at,"uv":way.uv})
}

pub(super) fn regions(v: &Value) -> Result<Value> {
    let [there, back] = both_ways(
        &field(v, "a")?,
        &field(v, "b")?,
        field(v, "parts")?,
        field(v, "tolerance")?,
    )?;
    Ok(json!({"there":one_way(&there),"back":one_way(&back),"continuousBound":false}))
}
