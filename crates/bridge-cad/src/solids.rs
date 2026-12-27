//! Retained primitives and regularized solid CSG. Placement is a positive
//! rigid transform. No triangle mesh is used as a Boolean operand.
use super::analytic::Shape;
use brep_core::{Model, analytic, transform};
use bridge_codec::{Result, Value, field, input, json, take_field};
use nurbs_intersect::vec3::{add, cross, norm, scale};

fn unit(a: [f64; 3]) -> Result<[f64; 3]> {
    let largest = a.into_iter().map(f64::abs).fold(0., f64::max);
    if largest == 0. || !a.iter().all(|x| x.is_finite()) {
        return Err(input("Expected a finite nonzero axis"));
    }
    let p = a.map(|x| x / largest);
    Ok(scale(p, 1. / norm(p)))
}

fn place(model: Model, origin: [f64; 3], axis: [f64; 3], shift: f64) -> Result<Model> {
    let z = unit(axis)?;
    let reference = if z[1].abs() <= 0.75 {
        [0., 1., 0.]
    } else {
        [0., 0., 1.]
    };
    let x = unit(cross(reference, z))?;
    let y = cross(z, x);
    let o = add(origin, scale(z, shift));
    if z == [0., 0., 1.] && o == [0.; 3] {
        return Ok(model);
    }
    let [a, b, c] = [0, 1, 2].map(|i| [x[i], y[i], z[i], o[i]]);
    let matrix = [a, b, c, [0., 0., 0., 1.]];
    transform::affine(&model, matrix)
}
fn build(s: &Value) -> Result<Model> {
    if s["kind"].as_str() == Some("gear") {
        return super::bore::gear(s);
    }
    if matches!(s["kind"].as_str(), Some("tube" | "frustum")) {
        let height = field(s, "height")?;
        let model = if s["kind"].as_str() == Some("tube") {
            analytic::tube(field(s, "outerRadius")?, field(s, "innerRadius")?, height)?
        } else {
            analytic::frustum(field(s, "bottomRadius")?, field(s, "topRadius")?, height)?
        };
        return place(model, field(s, "origin")?, field(s, "axis")?, 0.);
    }
    match Shape::read(s)? {
        Shape::Plane(_) => Err(input("An infinite plane is not a closed solid")),
        Shape::Sphere { center, radius } => {
            let model = if s["poleCharts"].as_bool() == Some(true) {
                analytic::sphere_exact(radius)?
            } else {
                analytic::sphere(radius)?
            };
            place(model, center, [0., 0., 1.], 0.)
        }
        Shape::Cylinder(c) => {
            let [lo, hi] = c.height;
            place(
                analytic::cylinder(c.radius, hi - lo)?,
                c.origin,
                c.direction,
                lo,
            )
        }
        Shape::Cone(c) => place(
            analytic::frustum(0., c.radius, c.height)?,
            c.apex,
            c.axis,
            0.,
        ),
        Shape::Torus(t) => place(analytic::torus(t.major, t.minor)?, t.center, t.axis, 0.),
    }
}
pub(super) fn primitive(v: &Value) -> Result<Value> {
    let model = build(&v["shape"])?;
    model.validate()?;
    Ok(json!({"model":model}))
}

pub(super) fn operand(v: &mut Value, key: &str) -> Result<Model> {
    if v[key].get("kind").is_some() {
        build(&v[key])
    } else {
        take_field(v, key)
    }
}
pub(super) fn clearance(mut v: Value) -> Result<Value> {
    use brep_core::clearance::check;
    let a = operand(&mut v, "first")?;
    let b = operand(&mut v, "second")?;
    let r = check(&a, &b, field(&v, "minimumMm")?, field(&v, "maxWork")?)?;
    Ok(clearance_value(&r))
}

fn decision(d: brep_core::clearance::Decision) -> &'static str {
    use brep_core::clearance::Decision;
    match d {
        Decision::Clear => "clear",
        Decision::VertexBelowMinimum => "vertexBelowMinimum",
        Decision::WorkLimit => "workLimit",
        Decision::Inconclusive => "inconclusive",
    }
}

fn clearance_value(r: &brep_core::clearance::Clearance) -> Value {
    let status = decision(r.decision);
    json!({"status":status,"minimumMm":r.requested_mm,"lowerMm":r.lower_mm,"method":r.method,
              "vertexPair":r.vertex_pair,"vertexUpperMm":r.vertex_upper_mm,
              "workUsed":r.work_used,"ringCells":r.ring_cells,"radialCells":r.radial_cells,
              "inputSelfIntersectionComplete":r.input_self_intersection_complete})
}

pub(super) fn assemble(mut v: Value) -> Result<Value> {
    let entries = bridge_codec::array_field(&v, "parts")?;
    if !(2..=32).contains(&entries.len()) {
        return Err(input("Expected 2..32 solid parts"));
    }
    let mut parts = Vec::with_capacity(entries.len());
    for i in 0..entries.len() {
        let value = v["parts"][i].take();
        parts.push(if value.get("kind").is_some() {
            build(&value)?
        } else {
            value_codec::from_value(value).map_err(|e| input(format!("Invalid part {i}: {e}")))?
        });
    }
    let minimum: f64 = field(&v, "minimumMm")?;
    let r = brep_core::clearance::assemble(parts, minimum, field(&v, "maxWork")?)?;
    let status = decision(r.decision);
    let pairs = r
        .pairs
        .iter()
        .map(|p| {
            let mut value = clearance_value(&p.clearance);
            value["parts"] = json!(p.parts);
            value
        })
        .collect::<Vec<_>>();
    let remaps = r
        .remaps
        .iter()
        .map(|map| {
            map.iter()
                .map(|(from, to)| json!({"from":from.to_string(),"to":to.to_string()}))
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    Ok(json!({"model":r.model,"report":{
        "status":status,"minimumMm":minimum,"lowerMm":r.lower_mm,
        "workUsed":r.work_used,"pairCount":r.pair_count,"blockingPair":r.blocking_pair,
        "pairs":pairs,"remaps":remaps,"inputSelfIntersectionComplete":r.input_self_intersection_complete
    }}))
}

pub(super) fn move_with_clearance(mut v: Value) -> Result<Value> {
    let moving = operand(&mut v, "moving")?;
    let fixed = operand(&mut v, "fixed")?;
    let path = if v["trajectory"].as_array().is_some() {
        let p: Vec<[f64; 3]> = take_field(&mut v, "trajectory")?;
        nurbs_core::primitives::polyline(&p, false)?
    } else {
        take_field(&mut v, "trajectory")?
    };
    let r = brep_core::clearance::translate(
        &moving,
        &fixed,
        &path,
        field(&v, "minimumMm")?,
        field(&v, "maxWork")?,
    )?;
    let intervals = r
        .intervals
        .iter()
        .map(|cell| {
            let mut item = clearance_value(&cell.clearance);
            item["span"] = json!(cell.span);
            item["parameter"] = json!(cell.parameter);
            item["vertexParameter"] = json!(cell.vertex_parameter);
            item
        })
        .collect::<Vec<_>>();
    let status = decision(r.decision);
    Ok(json!({"model":r.model,"report":{
        "status":status,"minimumMm":r.requested_mm,"lowerMm":r.lower_mm,"domain":r.domain,
        "certifiedUntil":r.certified_until,"translationMm":r.translation_mm,"placementErrorMm":r.placement_error_mm,
        "intervals":intervals,"cells":r.cells,"workUsed":r.work_used,
        "inputSelfIntersectionComplete":r.input_self_intersection_complete
    }}))
}

pub(super) fn turn_with_clearance(mut v: Value) -> Result<Value> {
    let moving = operand(&mut v, "moving")?;
    let fixed = operand(&mut v, "fixed")?;
    let r = brep_core::clearance::rotate(
        &moving,
        &fixed,
        brep_core::clearance::Screw {
            origin: field(&v, "originMm")?,
            axis: field(&v, "axis")?,
            degrees: field(&v, "angleDeg")?,
            shift_mm: field(&v, "shiftMm")?,
        },
        field(&v, "minimumMm")?,
        field(&v, "maxWork")?,
    )?;
    let intervals = r
        .intervals
        .iter()
        .map(|cell| {
            let mut item = clearance_value(&cell.clearance);
            item["degrees"] = json!(cell.degrees);
            item["reachMm"] = json!(cell.reach_mm);
            item
        })
        .collect::<Vec<_>>();
    let status = decision(r.decision);
    Ok(json!({"model":r.model,"report":{
        "status":status,"minimumMm":r.requested_mm,"lowerMm":r.lower_mm,
        "certifiedUntilDeg":r.certified_until_degrees,"placementErrorMm":r.placement_error_mm,
        "intervals":intervals,"cells":r.cells,"workUsed":r.work_used,
        "inputSelfIntersectionComplete":r.input_self_intersection_complete
    }}))
}

pub(super) fn boolean(mut v: Value) -> Result<Value> {
    let first = operand(&mut v, "first")?;
    let second = operand(&mut v, "second")?;
    let op = v["operation"]
        .as_str()
        .ok_or_else(|| input("Expected a solid Boolean operation"))?;
    let model = brep_core::boolean(&first, &second, op)?;
    if let Some(limit) = v.get("maxToleranceMm") {
        let cap = limit
            .as_f64()
            .filter(|x| x.is_finite() && *x > 0.)
            .ok_or_else(|| input("Expected a finite positive tolerance cap"))?;
        if model.tolerance_mm > cap {
            return Err(input(
                "Solid Boolean exceeds the supplied result tolerance cap",
            ));
        }
    }
    Ok(json!({"model":model}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tilted_axis_uses_unit_distance_and_the_homogeneous_row() {
        let input = json!({"kind":"cylinder","origin":[1.,2.,3.],"axis":[0.,6.,8.],"heights":[-2.,4.],"radius":1.25});
        let model = build(&input).unwrap();
        let c = brep_core::intersections::recognize_cylinder(&model)
            .unwrap()
            .unwrap();
        for (a, b) in c.center.into_iter().zip([1., 2.6, 3.8]) {
            assert!((a - b).abs() < 1e-12);
        }
        assert!((c.half_height - 3.).abs() < 1e-12);
        assert!((c.radius - 1.25).abs() < 1e-12);
    }

    #[test]
    fn a_displaced_operand_can_be_supplied_as_a_primitive_or_model() {
        let sphere = json!({"kind":"sphere","center":[8.,0.,0.],"radius":1.});
        let first = json!({"kind":"sphere","center":[0.,0.,0.],"radius":2.});
        let model = build(&sphere).unwrap();
        for second in [sphere, json!(model)] {
            let request = json!({"first":first,"second":second,"operation":"union"});
            let result = boolean(request.clone()).unwrap();
            let body: Model = field(&result, "model").unwrap();
            assert_eq!(body.bodies.len(), 2);
            let mut strict = request;
            strict["maxToleranceMm"] = json!(1e-12);
            assert!(boolean(strict).is_err());
        }
    }
}
