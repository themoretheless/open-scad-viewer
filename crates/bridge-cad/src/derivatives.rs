//! One-sided polynomial limits, batched in request order. A separate compact
//! normal result is used by NURBS shading without sending full jets per corner.
use bridge_codec::{Result, Value, array_field, encode, field, input, json, require_exact_fields};
use nurbs_core::core::derivatives::{MAX_DERIVATIVE_ORDER, Side};
use nurbs_core::{NurbsCurve, NurbsSurface, surface::SurfaceRefSampler};

fn side(p: &Value, key: &str) -> Result<Side> {
    match p.get(key) {
        None => Ok(Side::Auto),
        Some(v) => match v.as_str() {
            Some("auto") => Ok(Side::Auto),
            Some("left") => Ok(Side::Left),
            Some("right") => Ok(Side::Right),
            _ => Err(input("A derivative side must be auto, left or right")),
        },
    }
}
use super::spline_keys::{CURVE, SURFACE, only as check_keys};
fn patch_point(sample: &Value) -> Result<(f64, f64, [Side; 2])> {
    check_keys(sample, &["u", "v", "sideU", "sideV"])?;
    Ok((
        field(sample, "u")?,
        field(sample, "v")?,
        [side(sample, "sideU")?, side(sample, "sideV")?],
    ))
}
fn order(q: &Value) -> Result<usize> {
    let n = field(q, "order")?;
    if n > MAX_DERIVATIVE_ORDER {
        return Err(input("Derivative order must be between 0 and 16"));
    }
    Ok(n)
}

pub(super) fn evaluate(v: &Value) -> Result<Value> {
    require_exact_fields(v, &["op", "query"], "Derivative request")?;
    let q = &v["query"];
    let kind = q["kind"]
        .as_str()
        .ok_or_else(|| input("Expected a derivative query kind"))?;
    let samples = array_field(q, "samples")?;
    let limit = if kind == "normals" { 4096 } else { 256 };
    if !(1..=limit).contains(&samples.len()) {
        return Err(input(format!("Expected 1 to {limit} derivative samples")));
    }
    let values = match kind {
        "curve" => {
            require_exact_fields(
                q,
                &["kind", "curve", "samples", "order"],
                "Curve derivative query",
            )?;
            check_keys(&q["curve"], CURVE)?;
            let n = order(q)?;
            let c: NurbsCurve = field(q, "curve")?;
            let mut out = Vec::with_capacity(samples.len());
            for sample in samples {
                check_keys(sample, &["u", "side"])?;
                out.push(c.derivatives_sided(field(sample, "u")?, n, side(sample, "side")?)?);
            }
            encode(out)?
        }
        "surface" | "normals" => {
            check_keys(&q["surface"], SURFACE)?;
            let surface: NurbsSurface = field(q, "surface")?;
            if kind == "surface" {
                require_exact_fields(
                    q,
                    &["kind", "surface", "samples", "order"],
                    "Surface derivative query",
                )?;
                let n = order(q)?;
                if samples.len() * (n + 1) * (n + 2) / 2 > 8192 {
                    return Err(input("At most 8192 mixed partials per request"));
                }
                let mut out = Vec::with_capacity(samples.len());
                for sample in samples {
                    let (u, v, sides) = patch_point(sample)?;
                    out.push(surface.derivatives_sided(u, v, n, sides)?);
                }
                encode(out)?
            } else {
                require_exact_fields(q, &["kind", "surface", "samples"], "Normal query")?;
                let sampler = SurfaceRefSampler::new(&surface)?;
                let mut out = Vec::with_capacity(samples.len());
                for sample in samples {
                    let (u, v, sides) = patch_point(sample)?;
                    out.push(sampler.unit_normal_sided(u, v, sides)?);
                }
                encode(out)?
            }
        }
        _ => return Err(input("Expected curve, surface or normals")),
    };
    Ok(json!({"result":{"kind":kind,"values":values}}))
}
