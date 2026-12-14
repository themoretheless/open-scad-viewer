//! Keep stack ordering and operation reports identical across native and WASM.
use brep_core::{Model, ruled};
use bridge_codec::{Result, Value, field, json, require_exact_fields, take_field};
use nurbs_core::surface::Surface;

fn stack(p: &nurbs_intersect::RuledStack) -> Value {
    json!({"levels":p.levels,"orientation":p.orientation,"volumeCells":p.volume_cells,"orderCells":p.order_cells})
}

fn encode(report: ruled::Outcome) -> Value {
    json!({"model":report.model,"stack":stack(&report.stack),"intervals":report.intervals})
}

pub(super) fn inspect(mut v: Value) -> Result<Value> {
    require_exact_fields(
        &v,
        &["op", "surfaces", "clearanceMm", "maxCells"],
        "Ruled volume stack",
    )?;
    let surfaces: Vec<Surface> = take_field(&mut v, "surfaces")?;
    Ok(stack(&nurbs_intersect::inspect_ruled_stack(
        &surfaces.iter().collect::<Vec<_>>(),
        field(&v, "clearanceMm")?,
        field(&v, "maxCells")?,
    )?))
}

pub(super) fn solid(mut v: Value) -> Result<Value> {
    require_exact_fields(
        &v,
        &["op", "surface", "cap", "toleranceMm", "maxCells"],
        "Ruled volume body",
    )?;
    Ok(encode(ruled::make_solid(
        &take_field(&mut v, "surface")?,
        &take_field(&mut v, "cap")?,
        field(&v, "toleranceMm")?,
        field(&v, "maxCells")?,
    )?))
}

pub(super) fn boolean(mut v: Value) -> Result<Value> {
    require_exact_fields(
        &v,
        &["op", "operands", "operation", "maxCells"],
        "Ruled volume CSG",
    )?;
    let inputs: Vec<Model> = take_field(&mut v, "operands")?;
    Ok(encode(ruled::boolean(
        &inputs.iter().collect::<Vec<_>>(),
        &field::<String>(&v, "operation")?,
        field(&v, "maxCells")?,
    )?))
}

fn division(p: &nurbs_intersect::RuledPartition) -> Value {
    let ring = |v: &[nurbs_intersect::RuledRim]| {
        v.iter()
            .map(|r| {
                json!({
                    "pcurve":r.uv,"pcurves":r.pcurves,"curves":r.images,"seam":r.seam,
                    "adjacentPanel":r.adjacent_panel,"ranks":r.ranks
                })
            })
            .collect::<Vec<_>>()
    };
    let panels = p.panels.iter().map(|v| ring(v)).collect::<Vec<_>>();
    let holes = p
        .holes
        .iter()
        .map(|v| v.iter().map(|h| ring(h)).collect::<Vec<_>>())
        .collect::<Vec<_>>();
    let maps=p.maps.iter().map(|m|json!({"transpose":m.transpose,"reverseU":m.reverse_u,"reverseV":m.reverse_v,"oppositeNormals":m.opposite_normals})).collect::<Vec<_>>();
    json!({"maps":maps,"axis":if p.axis==0 {"u"} else {"v"},"orientation":p.orientation,
        "seamCount":p.seam_count,"levels":p.levels,"panels":panels,"holes":holes,"footprints":p.footprints,"work":p.work})
}

fn footprints(v: &mut Value) -> Result<Vec<ruled::RuledFootprint>> {
    if v.get("footprints").is_none() {
        return Ok(vec![]);
    }
    let input: Vec<Value> = take_field(v, "footprints")?;
    if input.len() > 16 {
        return Err(bridge_codec::input("Expected at most 16 UV footprints"));
    }
    input
        .into_iter()
        .map(|mut f| {
            if f.get("center").is_some() {
                require_exact_fields(
                    &f,
                    &["surface", "center", "axisU", "axisV"],
                    "Ruled ellipse",
                )?;
                return Ok(ruled::RuledFootprint::Ellipse {
                    surface: field(&f, "surface")?,
                    center: field(&f, "center")?,
                    axis_u: field(&f, "axisU")?,
                    axis_v: field(&f, "axisV")?,
                });
            }
            let has_holes = f.get("holes").is_some();
            let fields: &[&str] = if has_holes {
                &["surface", "outer", "holes"]
            } else {
                &["surface", "outer"]
            };
            require_exact_fields(&f, fields, "Ruled footprint")?;
            Ok(ruled::RuledPolygon {
                surface: field(&f, "surface")?,
                outer: take_field(&mut f, "outer")?,
                holes: if has_holes {
                    take_field(&mut f, "holes")?
                } else {
                    vec![]
                },
            }
            .into())
        })
        .collect()
}
pub(super) fn partition(mut v: Value) -> Result<Value> {
    let windows = footprints(&mut v)?;
    require_exact_fields(
        &v,
        &["op", "surfaces", "maxWork"],
        "Projected NURBS partition",
    )?;
    let inputs: Vec<Surface> = take_field(&mut v, "surfaces")?;
    Ok(division(&nurbs_intersect::partition_ruled_footprints(
        &inputs.iter().collect::<Vec<_>>(),
        &windows,
        field(&v, "maxWork")?,
    )?))
}

pub(super) fn cut(mut v: Value) -> Result<Value> {
    require_exact_fields(
        &v,
        &["op", "operands", "operation", "maxWork"],
        "Crossing ruled solids",
    )?;
    let inputs: Vec<Model> = take_field(&mut v, "operands")?;
    let r = ruled::partition_boolean(
        &inputs.iter().collect::<Vec<_>>(),
        &field::<String>(&v, "operation")?,
        field(&v, "maxWork")?,
    )?;
    Ok(json!({"model":r.model,"partition":division(&r.partition),"intervals":r.intervals}))
}

pub(super) fn slice(mut v: Value) -> Result<Value> {
    require_exact_fields(
        &v,
        &["op", "model", "surface", "maxWork"],
        "Freeform section",
    )?;
    let r = ruled::slice_solid(
        &take_field(&mut v, "model")?,
        &take_field(&mut v, "surface")?,
        field(&v, "maxWork")?,
    )?;
    encode_slice(r)
}

fn encode_slice(r: ruled::Slice) -> Result<Value> {
    let regions = r.regions.iter().map(|x| x.as_str()).collect::<Vec<_>>();
    Ok(
        json!({"below":r.below,"above":r.above,"inside":r.inside,"outside":r.outside,
        "curves":r.curves,"regions":regions,"partition":division(&r.partition)}),
    )
}

fn rule(v: &Value) -> Result<ruled::Rule> {
    use ruled::{Rule::*, Side::*};
    require_exact_fields(v, &["operation", "first", "second"], "Material rule")?;
    let (a, b) = (field(v, "first")?, field(v, "second")?);
    Ok(match v["operation"].as_str() {
        Some("between") => Between(a, b, None),
        Some("betweenAbove") => Between(a, b, Some(Above)),
        Some("betweenBelow") => Between(a, b, Some(Below)),
        Some("clipAbove") => Clip(a, b, Above),
        Some("clipBelow") => Clip(a, b, Below),
        Some("trim") => Trim(a, b),
        Some("union") => Union(a, b),
        Some("difference") => Difference(a, b),
        Some("intersection") => Intersection(a, b),
        Some("xor") => Xor(a, b),
        _ => return Err(bridge_codec::input("Unknown material rule")),
    })
}
pub(super) fn regions(mut v: Value, cut: bool) -> Result<Value> {
    let mut keys = vec!["op", "surfaces", "rules", "toleranceMm", "maxWork"];
    if cut {
        keys.push("surface");
    }
    let windows = footprints(&mut v)?;
    require_exact_fields(&v, &keys, "Freeform regions")?;
    let sheets: Vec<Surface> = take_field(&mut v, "surfaces")?;
    let list = bridge_codec::array_field(&v, "rules")?;
    if !(1..=64).contains(&list.len()) {
        return Err(bridge_codec::input("Expected 1..64 material rules"));
    }
    let rules = list.iter().map(rule).collect::<Result<Vec<_>>>()?;
    if cut {
        return encode_slice(ruled::slice_trimmed_regions(
            &sheets.iter().collect::<Vec<_>>(),
            &rules,
            &windows,
            &take_field(&mut v, "surface")?,
            field(&v, "toleranceMm")?,
            field(&v, "maxWork")?,
        )?);
    }
    let r = ruled::build_trimmed_regions(
        &sheets.iter().collect::<Vec<_>>(),
        &rules,
        &windows,
        field(&v, "toleranceMm")?,
        field(&v, "maxWork")?,
    )?;
    Ok(json!({"model":r.model,"partition":division(&r.partition),"intervals":r.intervals}))
}
