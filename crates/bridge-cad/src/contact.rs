//! Supporting contacts refer to operand-local retained topology.
use brep_core::{
    Model,
    contact::supporting_plane::{Source, inspect},
};
use bridge_codec::{Result, Value, field, json, take_field};

fn source(s: Source) -> Value {
    let (kind, index) = match s {
        Source::Vertex(i) => ("vertex", i),
        Source::Edge(i) => ("edge", i),
        Source::Face(i) => ("face", i),
    };
    json!({"kind":kind,"index":index})
}

pub(super) fn support(mut v: Value) -> Result<Value> {
    let first: Model = take_field(&mut v, "first")?;
    let second: Model = take_field(&mut v, "second")?;
    let normal = if v.get("normal").is_some() {
        field(&v, "normal")?
    } else {
        None
    };
    let r = inspect(&first, &second, normal, field(&v, "maxWork")?)?;
    let mut points = 0;
    let mut curves = 0;
    let components = r
        .components
        .iter()
        .map(|c| {
            let kind = if c.curve.is_some() {
                curves += 1;
                "curve"
            } else {
                points += 1;
                "point"
            };
            json!({"kind":kind,"point":c.point,"curve":c.curve,"orders":c.orders,
            "multiplicity":c.multiplicity,"source":c.source.map(source),
            "roundingUpperMm":c.rounding_upper_mm})
        })
        .collect::<Vec<_>>();
    let classification = match (points, curves) {
        (0, 0) => "separated",
        (0, _) => "curveContact",
        (_, 0) => "pointContact",
        _ => "mixedContact",
    };
    Ok(
        json!({"classification":classification, "normal":r.normal, "gapLowerMm":r.gap_lower_mm,
        "components":components,"work":r.work,"permitsTopologyChange":false}),
    )
}
