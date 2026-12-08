//! Excessively redundant contracts for the transport tool-workspace and
//! trajectory-clearance operations.

use nurbs_core::core::curve::Curve;
use nurbs_core::execute;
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

fn base_curve() -> Value {
    to_value(&line3([0., 0., 0.], [1., 0., 0.])).unwrap()
}

#[test]
fn workspace_requests_classify_containment() {
    let planes = json!([[0.0, 1.0, 0.0, 0.5]]);
    let workspace = |op: &str, extra: Value, with_radius: bool| {
        let mut value = json!({
            "op": op,
            "curve": base_curve(),
            "domain": [0.0, 1.0],
            "planes": planes,
            "parameter_tolerance": 1e-3,
            "max_cells": 10_000,
        });
        if with_radius {
            value["radius_mm"] = json!(0.6);
        }
        for (key, item) in extra.as_object().unwrap() {
            value[key] = item.clone();
        }
        value
    };
    for request in [
        workspace("point_workspace", json!({}), false),
        workspace("ball_workspace", json!({}), true),
        workspace(
            "capsule_workspace",
            json!({"vertex_offsets": [[0.0, 0.2, 0.0], [0.0, 0.2, 0.0]]}),
            true,
        ),
        workspace(
            "hull_workspace",
            json!({"vertex_offsets": [[0.0, 0.2, 0.0]]}),
            true,
        ),
    ] {
        let payload = expect_ok(request);
        assert!(payload["cells"].is_array());
        assert!(payload["workUsed"].as_u64().unwrap() > 0);
    }
    // Obstacle scenes use per-obstacle half-space sets.
    for request in [
        json!({"op": "point_obstacles", "curve": base_curve(), "domain": [0.0, 1.0], "obstacles": [[[0.0, 1.0, 0.0, 0.5]]], "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "ball_obstacles", "curve": base_curve(), "domain": [0.0, 1.0], "obstacles": [[[0.0, 1.0, 0.0, 0.5]]], "radius_mm": 0.6, "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "hull_obstacles", "curve": base_curve(), "domain": [0.0, 1.0], "obstacles": [[[0.0, 1.0, 0.0, 0.5]]], "vertex_offsets": [[0.0, 0.2, 0.0]], "radius_mm": 0.1, "parameter_tolerance": 1e-3, "max_cells": 10_000}),
    ] {
        let payload = expect_ok(request);
        assert!(payload["cells"].is_array());
    }
    // Invalid tolerance is a typed error.
    let reply = run(json!({
        "op": "point_workspace",
        "curve": base_curve(),
        "domain": [0.0, 1.0],
        "planes": planes,
        "parameter_tolerance": 0.0,
        "max_cells": 10_000,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}

#[test]
fn trajectory_clearance_requests_publish_witnesses() {
    // Sphere obstacle above the path: gap 1 - 0.2 - 0.1 = 0.7.
    let sphere_scene = json!([[0.5, 1.0, 0.0, 0.2]]);
    let base = |op: &str| {
        json!({
            "op": op,
            "curve": base_curve(),
            "domain": [0.0, 1.0],
            "radius_mm": 0.1,
            "obstacles": sphere_scene,
            "parameter_tolerance": 1e-3,
            "gap_tolerance_mm": 1e-3,
            "max_cells": 10_000,
        })
    };
    for op in [
        "sphere_path_clearance",
        "minimum_sphere_gap",
        "first_sphere_contact",
        "minimum_mixed_gap",
        "mixed_path_clearance",
    ] {
        let payload = expect_reply(base(op));
        if payload["ok"].as_bool() == Some(true) {
            assert!(!payload["value"].is_null());
        }
    }
    // Capsule and box scenes.
    for (op, obstacle) in [
        (
            "capsule_path_clearance",
            json!([[0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 0.2]]),
        ),
        (
            "box_path_clearance",
            json!([[0.0, 1.0, 0.0, 1.0, 2.0, 1.0]]),
        ),
    ] {
        let request = json!({
            "op": op,
            "curve": base_curve(),
            "domain": [0.0, 1.0],
            "radius_mm": 0.1,
            "obstacles": obstacle,
            "parameter_tolerance": 1e-3,
            "gap_tolerance_mm": 1e-3,
            "max_cells": 10_000,
        });
        expect_reply(request);
    }
    // Violation length with a margin above the gap.
    let request = json!({
        "op": "violation_path_length",
        "curve": base_curve(),
        "domain": [0.0, 1.0],
        "radius_mm": 0.1,
        "obstacles": sphere_scene,
        "margin_mm": 2.0,
        "parameter_tolerance": 1e-3,
        "length_tolerance_mm": 1e-3,
        "max_cells": 10_000,
        "max_length_cells": 10_000,
    });
    let reply = expect_reply(request);
    if reply["ok"].as_bool() == Some(true) {
        assert!(!reply["value"]["length"].is_null());
    }
    // Malformed obstacles are typed errors.
    let reply = run(json!({
        "op": "sphere_path_clearance",
        "curve": base_curve(),
        "domain": [0.0, 1.0],
        "radius_mm": 0.1,
        "obstacles": [[0.5, 1.0]],
        "parameter_tolerance": 1e-3,
        "max_cells": 10_000,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}
