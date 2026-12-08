//! Excessively redundant contracts for the transport face-clearance and
//! rotating-tool operations.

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

fn plate(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn uv_square_loops() -> Value {
    let pieces = [
        line2([0.2, 0.2], [0.8, 0.2]),
        line2([0.8, 0.2], [0.8, 0.8]),
        line2([0.8, 0.8], [0.2, 0.8]),
        line2([0.2, 0.8], [0.2, 0.2]),
    ];
    json!([to_value(&pieces).unwrap()])
}

#[test]
fn face_clearance_requests_publish_decisions() {
    let surface = plate(0.);
    let raised = line3([0.2, 0.5, 1.], [0.8, 0.5, 1.]);
    let curve_decision = expect_ok(json!({
        "op": "curve_patch_clearance",
        "curve": to_value(&raised).unwrap(),
        "surface": to_value(&surface).unwrap(),
        "minimum_mm": 0.5,
        "tolerance_mm": 1e-6,
        "max_cells": 10_000,
    }));
    assert!(!curve_decision["decision"].is_null());
    assert!(!curve_decision["bounds_mm"].is_null());
    let upper = plate(1.);
    let pair_decision = expect_ok(json!({
        "op": "patch_pair_clearance",
        "surface": to_value(&surface).unwrap(),
        "other_surface": to_value(&upper).unwrap(),
        "minimum_mm": 0.5,
        "tolerance_mm": 1e-6,
        "max_cells": 10_000,
    }));
    assert!(!pair_decision["decision"].is_null());
    // Trimmed-face clearance with authored UV loops on both plates.
    let loops = uv_square_loops();
    expect_reply(json!({
        "op": "trimmed_face_clearance",
        "surface": to_value(&surface).unwrap(),
        "other_surface": to_value(&upper).unwrap(),
        "loops": loops,
        "other_loops": loops,
        "minimum_mm": 0.5,
        "tolerance_mm": 1e-6,
        "tolerance_uv": 1e-6,
        "max_cells": 10_000,
        "max_domain_cells": 10_000,
    }));
    // Swept-ball clearance against the trimmed plate.
    expect_reply(json!({
        "op": "swept_ball_face_clearance",
        "surface": to_value(&surface).unwrap(),
        "curve": to_value(&line3([0.2, 0.5, 1.0], [0.8, 0.5, 1.0])).unwrap(),
        "loops": loops,
        "radius_mm": 0.1,
        "tolerance_mm": 1e-6,
        "tolerance_uv": 1e-6,
        "max_cells": 10_000,
        "max_domain_cells": 10_000,
    }));
    // Nonpositive minimum is a typed error.
    let reply = run(json!({
        "op": "curve_patch_clearance",
        "curve": to_value(&raised).unwrap(),
        "surface": to_value(&surface).unwrap(),
        "minimum_mm": -1.0,
        "tolerance_mm": 1e-6,
        "max_cells": 10_000,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}

#[test]
fn rotating_tool_requests_publish_workspace_cells() {
    let position = line2([0., 0.], [1., 0.]);
    let direction = line2([1., 0.], [1., 0.]);
    let curves = json!([to_value(&position).unwrap(), to_value(&direction).unwrap()]);
    let base = json!({
        "curves": curves,
        "vertex_offsets": [[0.0, 0.2]],
        "planes": [[0.0, 1.0, 0.5]],
        "obstacles": [[[0.0, 1.0, 0.5]]],
        "radius_profile": [[0.0, 0.1], [1.0, 0.1]],
        "domain": [0.0, 1.0],
        "parameter_tolerance": 1e-3,
        "gap_tolerance_mm": 1e-3,
        "max_cells": 10_000,
    });
    let with = |op: &str, extra: Value| {
        let mut value = base.clone();
        value["op"] = json!(op);
        for (key, item) in extra.as_object().unwrap() {
            value[key] = item.clone();
        }
        value
    };
    for op in ["rotating_hull_workspace", "profiled_rotating_workspace"] {
        let payload = expect_ok(with(op, json!({})));
        assert!(payload["cells"].is_array());
        assert!(payload["workUsed"].as_u64().unwrap() > 0);
    }
    for op in ["minimum_rotating_hull_gap", "minimum_profiled_rotating_gap"] {
        let payload = expect_ok(with(op, json!({})));
        assert!(!payload["gap"].is_null());
    }
    for op in [
        "rotating_hull_obstacles",
        "rounded_rotating_obstacles",
        "rotating_face_obstacles",
        "rotating_corner_obstacles",
        "rotating_asymmetric_obstacles",
        "rotating_skew_obstacles",
        "rotating_chord_obstacles",
        "rotating_clipped_chord_obstacles",
        "rotating_exact_chord_obstacles",
        "profiled_rotating_obstacles",
    ] {
        let mut request = with(op, json!({"radius_mm": 0.1}));
        if op == "rotating_hull_obstacles" || op == "rounded_rotating_obstacles" {
            request.as_object_mut().unwrap().remove("radius_profile");
        }
        expect_reply(request);
    }
    // Invalid tolerance is a typed error.
    let mut invalid = with("rotating_hull_workspace", json!({}));
    invalid["parameter_tolerance"] = json!(0.0);
    assert_eq!(run(invalid)["ok"].as_bool(), Some(false));
}
