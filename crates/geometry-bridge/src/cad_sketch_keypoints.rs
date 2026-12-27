//! What a pointer catches on a sketch, in the coordinates of its plane.
use super::{Result, Value, encode, field, input};
use crate::cad_body_keypoints::points;
use geometry_ops::keypoints::{Geometry, Kind, length, sub};
use nurbs_core::curve::Curve;
use planar_geometry::rings;
use value_codec::json;

/// Short parts of each span of a curve.
const PARTS: usize = 16;

pub fn geometry(v: Value) -> Result<Value> {
    let sketch = &v["sketch"];
    let present = |name: &str| sketch.get(name).filter(|v| !v.is_null());
    let mut out = Geometry::default();
    let (mut curves, mut arcs) = (Vec::new(), Vec::new());
    if let Some(profile) = present("retainedProfile") {
        for curve in field::<Vec<Vec<Curve>>>(profile, "loops")?
            .into_iter()
            .flatten()
        {
            curves.extend(outline(&mut out, curve)?);
        }
    } else if let Some(record) = present("analytic") {
        let [x, y]: [f64; 2] = field(record, "center")?;
        out.add([x, y, 0.], Kind::Center);
        if let Some(arc) = crate::cad_sketch::ellipse(record)? {
            let (sin, cos) = arc.rotation.to_radians().sin_cos();
            let [a, b] = arc.radii;
            let curve = nurbs_core::primitives::ellipse_arc(
                [x, y, 0.],
                [a * cos, a * sin, 0.],
                [-b * sin, b * cos, 0.],
                arc.start,
                arc.sweep,
            )?;
            curves.extend(outline(&mut out, curve)?);
        } else {
            let whole = record["kind"] == "circle";
            let [radius, start, sweep] =
                ["radius", "start", "sweep"].map(|name| field(record, name));
            let (radius, start, sweep): (f64, f64, f64) = (radius?, start?, sweep?);
            let marks = if whole {
                [0., 90., 180., 270.]
                    .map(|angle| (angle, Kind::Quadrant))
                    .to_vec()
            } else {
                vec![
                    (start, Kind::Vertex),
                    (start + sweep, Kind::Vertex),
                    (start + sweep / 2., Kind::Midpoint),
                ]
            };
            for (angle, kind) in marks {
                let (sin, cos) = f64::to_radians(angle).sin_cos();
                out.add([x + radius * cos, y + radius * sin, 0.], kind);
            }
            arcs.push(
                json!({"center": [x, y, 0.], "radius": radius, "start": start, "sweep": sweep}),
            );
        }
    } else {
        polygon(
            &mut out,
            &field::<Vec<[f64; 2]>>(sketch, "points")?,
            field(sketch, "closed")?,
        );
    }
    let lines = encode(&out.lines)?;
    Ok(json!({"points": points(&out), "lines": lines, "curves": curves, "arcs": arcs}))
}

fn polygon(out: &mut Geometry, points: &[[f64; 2]], closed: bool) {
    let flat = |[x, y]: [f64; 2]| [x, y, 0.];
    let places: Vec<_> = points.iter().copied().map(flat).collect();
    if closed && points.len() >= 3 {
        let ring = vec![points.to_vec()];
        if rings::area(points).abs() > 1e-12
            && let Some(center) = rings::centroid(&ring)
        {
            out.add(flat(center), Kind::Center);
        }
        let center = out.points.first().map(|target| target.point);
        out.bounds_center(&places);
        // One mark is enough where both centers are the same.
        if let (Some(center), Some(bounds)) = (center, out.points.last())
            && bounds.kind == Kind::BoundsCenter
            && length(sub(center, bounds.point)) < 1e-7
        {
            out.points.pop();
        }
    }
    for &place in &places {
        out.add(place, Kind::Vertex);
    }
    let ends = places.iter().zip(
        places
            .iter()
            .skip(1)
            .chain(places.first().filter(|_| closed)),
    );
    for (&a, &b) in ends {
        out.lines.push([a, b]);
        out.add(std::array::from_fn(|k| (a[k] + b[k]) / 2.), Kind::Midpoint);
    }
}

/// Ends, the middle and the line of a curve; the curve itself unless it is straight.
fn outline(out: &mut Geometry, mut curve: Curve) -> Result<Option<Value>> {
    curve.validate()?;
    for place in &mut curve.control_points {
        let [x, y, ..] = **place else {
            return Err(input("Sketch curves are flat"));
        };
        *place = vec![x, y, 0.];
    }
    let at = |t: f64| -> Result<[f64; 3]> {
        let place = curve.evaluate(t)?.point;
        place
            .try_into()
            .map_err(|_| input("Sketch curves are flat"))
    };
    let [first, last] = curve.domain();
    out.add(at(first)?, Kind::Vertex);
    out.add(at(last)?, Kind::Vertex);
    out.add(at((first + last) / 2.)?, Kind::Midpoint);
    let mut knots = curve.knots[curve.degree..=curve.control_points.len()].to_vec();
    knots.dedup();
    if curve.degree == 1 {
        let places = knots.iter().map(|&t| at(t)).collect::<Result<Vec<_>>>()?;
        out.lines.extend(places.array_windows().copied());
        return Ok(None);
    }
    let mut breaks = vec![first];
    for &[low, high] in knots.array_windows() {
        // The width of a span can round up, and past the end the curve has no point.
        let part = |i: usize| (low + (high - low) * i as f64 / PARTS as f64).min(high);
        breaks.extend((1..=PARTS).map(part));
    }
    Ok(Some(json!({"curve": encode(&curve)?, "breaks": breaks})))
}
