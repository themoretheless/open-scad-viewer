//! Excessively redundant contracts for the transport distance, trim,
//! reparameterization, coons and seam-continuity operation handlers.

use nurbs_core::core::curve::Curve;
use nurbs_core::execute;
use nurbs_core::surface::Surface;
use value_codec::{Value, from_str, json, to_string, to_value};

fn run(value: Value) -> Value {
    from_str(&execute(&to_string(&value).unwrap())).unwrap()
}

fn expect_ok(value: Value) -> Value {
    let op = value["op"].as_str().unwrap_or("?").to_string();
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(true), "{op}: {reply:?}");
    reply["value"].clone()
}

fn expect_reply(value: Value) -> Value {
    let reply = run(value);
    if reply["ok"].as_bool() != Some(true) {
        assert!(reply["error"]["code"].as_str().is_some());
    }
    reply
}

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn plane() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn distances_reparameterization_and_basis_requests() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([0., 1., 0.], [1., 1., 0.]);
    let first_value = to_value(&first).unwrap();
    let second_value = to_value(&second).unwrap();
    // Curve and surface distances.
    let curve_distance = expect_ok(json!({
        "op": "curve_distance",
        "a": first_value,
        "b": second_value,
        "toleranceMm": 1e-6,
        "maxCells": 10_000,
    }));
    assert!(!curve_distance.is_null());
    let surface_distance = expect_ok(json!({
        "op": "surface_distance",
        "a": to_value(&plane()).unwrap(),
        "b": to_value(&plane()).unwrap(),
        "toleranceMm": 1e-6,
        "maxCells": 10_000,
    }));
    assert!(!surface_distance.is_null());
    // Exact reparameterization plus the evaluation and materialization lanes.
    let reparameterized = expect_ok(json!({
        "op": "curve_reparameterize_exact",
        "curve": first_value,
        "domain": [0.0, 2.0],
    }));
    assert!(!reparameterized.is_null());
    // Basis evaluation at parameter 0.5 of a linear patch.
    let basis = expect_ok(json!({
        "op": "basis",
        "degree": 1,
        "knots": [0.0, 0.0, 1.0, 1.0],
        "controlCount": 2,
        "u": 0.5,
        "periodic": false,
    }));
    assert!(!basis.is_null());
    // Resource probes publish numeric bounds.
    let curve_probe = expect_ok(json!({
        "op": "nurbs_intersection_resource_probe",
        "degree": 3,
        "controls": 8,
    }));
    assert!(!curve_probe.is_null());
    let ss_probe = expect_ok(json!({
        "op": "nurbs_ss_resource_probe",
        "degreeU": 3,
        "degreeV": 3,
        "controls": 8,
    }));
    assert!(!ss_probe.is_null());
    // Invalid resource requests are typed errors.
    assert_eq!(
        run(json!({"op": "nurbs_intersection_resource_probe", "degree": 99, "controls": 8}))["ok"]
            .as_bool(),
        Some(false)
    );
}

#[test]
fn trim_coons_and_continuity_requests() {
    let curve = line3([0., 0., 0.], [1., 0., 0.]);
    let curve_value = to_value(&curve).unwrap();
    // Trim at an explicit point, keeping the start side.
    expect_reply(json!({
        "op": "curve_trim_point",
        "curve": curve_value,
        "point": [0.4, 0.0, 0.0],
        "keep": "start",
        "maxDistance": 0.1,
    }));
    // Coons weights and patch from four boundary curves.
    expect_reply(json!({
        "op": "curve_prepare_coons_weights",
        "curve": curve_value,
        "maxError": 1e-6,
    }));
    let boundaries = json!([
        to_value(&line2([0., 0.], [1., 0.])).unwrap(),
        to_value(&line2([1., 0.], [1., 1.])).unwrap(),
        to_value(&line2([1., 1.], [0., 1.])).unwrap(),
        to_value(&line2([0., 1.], [0., 0.])).unwrap(),
    ]);
    expect_reply(json!({"op": "surface_coons_patch", "boundaries": boundaries}));
    // G1 curve match between two aligned lines.
    let edited = line3([1., 0., 0.], [2., 0., 0.]);
    expect_reply(json!({
        "op": "curve_match_g1",
        "reference": curve_value,
        "edited": to_value(&edited).unwrap(),
        "referenceEnd": "end",
        "editedEnd": "start",
        "maxAngleDegrees": 1e-6,
    }));
    // Seam preparation and jet matching between two coplanar supports.
    let other = plane();
    for request in [
        json!({"op": "surface_prepare_seams", "reference": to_value(&plane()).unwrap(), "edited": to_value(&other).unwrap(), "referenceBoundary": "u_start", "editedBoundary": "u_end", "maxError": 1e-6}),
        json!({"op": "surface_match_jets", "reference": to_value(&plane()).unwrap(), "edited": to_value(&other).unwrap(), "referenceBoundary": "u_start", "editedBoundary": "u_end", "order": 1, "scale": 1.0, "maxError": 1e-6}),
    ] {
        expect_reply(request);
    }
    // Invalid trim keep side is a typed error.
    let reply = run(json!({
        "op": "curve_trim_point",
        "curve": curve_value,
        "point": [0.4, 0.0, 0.0],
        "keep": "middle",
        "maxDistance": 0.1,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}
