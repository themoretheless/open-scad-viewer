//! Native planar sketch placement and analytic circle/arc display sampling.
use super::{Result, Value, encode, field, input};
use planar_geometry::sketch_ellipse::EllipseArc;
pub(crate) use planar_geometry::sketch_shapes::arc_direction;
fn curve(v: &Value) -> Result<planar_geometry::sketch_transform::AnalyticCurve> {
    use planar_geometry::{sketch_shapes::CurveKind, sketch_transform::AnalyticCurve};
    let kind = match v["kind"].as_str() {
        Some("circle") => CurveKind::Circle,
        Some("arc") => CurveKind::Arc,
        _ => return Err(input("Invalid circle or arc parameters.")),
    };
    Ok(AnalyticCurve {
        kind,
        center: field(v, "center")?,
        radius: field(v, "radius")?,
        start: field(v, "start")?,
        sweep: field(v, "sweep")?,
    })
}
/// The arc of an ellipse, or `None` for a circle or an arc of a circle.
pub(crate) fn ellipse(v: &Value) -> Result<Option<EllipseArc>> {
    if v["kind"].as_str() != Some("ellipse-arc") {
        return Ok(None);
    }
    let arc = EllipseArc {
        center: field(v, "center")?,
        radii: [field(v, "radiusA")?, field(v, "radiusB")?],
        rotation: field(v, "rotation")?,
        start: field(v, "start")?,
        sweep: field(v, "sweep")?,
    };
    arc.validate()?;
    Ok(Some(arc))
}
/// Similarity of an ellipse arc in its stored record.
pub(crate) fn move_ellipse(
    record: &mut Value,
    arc: EllipseArc,
    center: [f64; 2],
    angle: f64,
    scale: f64,
) -> Result<EllipseArc> {
    let moved = arc.moved(center, angle, scale);
    moved.validate()?;
    record["center"] = encode(moved.center)?;
    record["radiusA"] = encode(moved.radii[0])?;
    record["radiusB"] = encode(moved.radii[1])?;
    record["rotation"] = encode(moved.rotation)?;
    Ok(moved)
}
pub fn sample(v: Value) -> Result<Value> {
    if let Some(arc) = ellipse(&v)? {
        return encode(arc.sample()?);
    }
    encode(curve(&v)?.sample()?)
}
pub fn transform(v: Value) -> Result<Value> {
    use planar_geometry::sketch_transform::{self, Transform};
    let mut sketch: Value = field(&v, "sketch")?;
    let ellipse = sketch.get("analytic").map(ellipse).transpose()?.flatten();
    let pivot = v
        .get("pivot")
        .filter(|p| !p.is_null())
        .map(|_| field(&v, "pivot"))
        .transpose()?;
    if let Some(arc) = ellipse {
        let options = Transform {
            delta: field(&v, "delta")?,
            angle: field(&v, "angle")?,
            scale: field(&v, "scale")?,
            pivot: Some(pivot.unwrap_or(arc.center)),
        };
        let center = sketch_transform::transform(&[arc.center], None, options)?.points[0];
        let moved = move_ellipse(
            &mut sketch["analytic"],
            arc,
            center,
            options.angle,
            options.scale,
        )?;
        sketch["points"] = encode(moved.sample()?)?;
        return Ok(sketch);
    }
    let analytic = sketch.get("analytic").map(curve).transpose()?;
    let result = sketch_transform::transform(
        &field::<Vec<[f64; 2]>>(&sketch, "points")?,
        analytic,
        Transform {
            delta: field(&v, "delta")?,
            angle: field(&v, "angle")?,
            scale: field(&v, "scale")?,
            pivot,
        },
    )?;
    sketch["points"] = encode(result.points)?;
    if let Some(curve) = result.analytic {
        let record = sketch
            .get_mut("analytic")
            .ok_or_else(|| input("Missing analytic record"))?;
        record["center"] = encode(curve.center)?;
        record["radius"] = encode(curve.radius)?;
        record["start"] = encode(curve.start)?;
    }
    Ok(sketch)
}

/// Place local 2D/3D points in an authored basis, retaining basis scale.
pub fn world_points(v: Value) -> Result<Value> {
    let points: Vec<Vec<f64>> = field(&v, "points")?;
    if points.len() > polygon_core::MAX_VERTICES {
        return Err(input("Sketch placement point budget exceeded."));
    }
    let plane: Value = field(&v, "plane")?;
    let origin: [f64; 3] = field(&plane, "origin")?;
    let u: [f64; 3] = field(&plane, "u")?;
    let w: [f64; 3] = field(&plane, "v")?;
    let plane = polygon_core::profile_tools::SketchPlane { origin, u, v: w };
    let local = points
        .into_iter()
        .map(|p| {
            if !(2..=3).contains(&p.len()) {
                return Err(input("Sketch placement requires 2D or 3D points."));
            }
            Ok([p[0], p[1], p.get(2).copied().unwrap_or(0.)])
        })
        .collect::<Result<Vec<_>>>()?;
    let result = plane.place(&local).map_err(|e| input(e.message))?;
    encode(result)
}

/// Legacy direct point transform around the arithmetic centroid, in native code.
pub fn transform_points(v: Value) -> Result<Value> {
    encode(geometry_ops::point_transform::transform_points(
        &field::<Vec<Vec<f64>>>(&v, "points")?,
        &field::<Vec<f64>>(&v, "delta")?,
        field(&v, "angle")?,
        field(&v, "scale")?,
    )?)
}
pub fn slot(v: Value) -> Result<Value> {
    encode(planar_geometry::sketch_shapes::slot(
        field(&v, "a")?,
        field(&v, "b")?,
        field(&v, "width")?,
    )?)
}

#[cfg(test)]
mod slot_tests {
    use super::super::json;
    use super::*;
    #[test]
    fn an_ellipse_arc_turns_scales_and_refuses_an_offset() {
        let arc = json!({"kind":"ellipse-arc","center":[10.,0.],"radiusA":8.,"radiusB":5.,"rotation":0.,"start":0.,"sweep":90.});
        let sketch = json!({"closed":false,"points":[[0.,0.]],"analytic":arc});
        let request =
            json!({"sketch":sketch,"delta":[1.,0.],"angle":90.,"scale":2.,"pivot":[0.,0.]});
        let moved = transform(request).unwrap();
        let a = &moved["analytic"];
        assert_eq!(a["rotation"], json!(90.));
        assert_eq!((&a["radiusA"], &a["radiusB"]), (&json!(16.), &json!(10.)));
        assert_eq!(a["sweep"], json!(90.));
        let first: [f64; 2] = value_codec::from_value(moved["points"][0].clone()).unwrap();
        assert!((first[0] - 1.).hypot(first[1] - 36.) < 1e-12);
        let request = json!({"sketch":moved,"distance":1.});
        assert!(super::super::cad_sketch_offset::offset(request).is_err());
    }
    #[test]
    fn capsule_bounds_and_invalid_centers() {
        let result = slot(super::super::json!({"a":[0.,0.],"b":[10.,0.],"width":4.})).unwrap();
        let points: Vec<[f64; 2]> = result
            .as_array()
            .unwrap()
            .iter()
            .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
            .collect();
        assert_eq!(points.len(), 66);
        assert!((points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min) + 2.).abs() < 1e-9);
        assert!(
            (points
                .iter()
                .map(|p| p[0])
                .fold(f64::NEG_INFINITY, f64::max)
                - 12.)
                .abs()
                < 1e-9
        );
        assert!(slot(super::super::json!({"a":[0.,0.],"b":[0.,0.],"width":4.})).is_err());
        assert!(slot(super::super::json!({"a":[0.,0.],"b":[10.,0.],"width":0.})).is_err());
    }
}
