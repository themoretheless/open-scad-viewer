//! Excessively redundant contracts for the transport chain-clearance,
//! scheduled tool-pair and variable-radius clearance operations.

use nurbs_core::core::curve::Curve;
use nurbs_core::execute;
use value_codec::{Value, from_str, json, to_string, to_value};

fn run(value: Value) -> Value {
    from_str(&execute(&to_string(&value).unwrap())).unwrap()
}

fn expect_reply(value: Value) -> Value {
    let op = value["op"].as_str().unwrap_or("?").to_string();
    let reply = run(value);
    if reply["ok"].as_bool() != Some(true) {
        assert!(reply["error"]["code"].as_str().is_some(), "{op}: {reply:?}");
    }
    reply
}

fn expect_ok(value: Value) -> Value {
    let op = value["op"].as_str().unwrap_or("?").to_string();
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(true), "{op}: {reply:?}");
    reply["value"].clone()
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

#[test]
fn chain_clearance_requests_publish_chain_reports() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([1., 0., 0.], [2., 0., 0.]);
    let curves = json!([to_value(&first).unwrap(), to_value(&second).unwrap()]);
    let base = json!({
        "curves": curves,
        "domains": [[0.0, 1.0], [0.0, 1.0]],
        "durations": [1.0, 1.0],
        "radius_mm": 0.1,
        "obstacles": [[0.5, 1.0, 0.0, 0.2]],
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
    // Minimum gap and violation timeline lanes.
    let gap = expect_ok(with("minimum_chain_gap", json!({"gap_tolerance_mm": 1e-3})));
    assert!(!gap["gap"].is_null());
    assert!(gap["workUsed"].as_u64().unwrap() > 0);
    for op in [
        "first_chain_violation",
        "last_chain_violation",
        "chain_violation_duration",
        "longest_chain_violation",
    ] {
        expect_reply(with(
            op,
            json!({"margin_mm": 1.5, "parameter_tolerance": 1e-3}),
        ));
    }
    expect_reply(with(
        "chain_clearance_timeline",
        json!({"margin_mm": 1.5, "parameter_tolerance": 1e-3}),
    ));
    // Empty chain is a typed error.
    let reply = run(json!({
        "op": "minimum_chain_gap",
        "curves": [],
        "domains": [],
        "durations": [],
        "radius_mm": 0.1,
        "obstacles": [[0.5, 1.0, 0.0, 0.2]],
        "gap_tolerance_mm": 1e-3,
        "max_cells": 10_000,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}

#[test]
fn scheduled_tool_pair_requests_publish_pair_reports() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([0., 1.0, 0.], [1., 1.0, 0.]);
    let base = json!({
        "curves": [to_value(&first).unwrap(), to_value(&second).unwrap()],
        "windows": [[0.0, 1.0], [0.0, 1.0]],
        "durations": [1.0, 1.0],
        "start_times": [0.0, 0.0],
        "radii_mm": [0.1, 0.1],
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
    let gap = expect_ok(with(
        "minimum_tool_pair_gap",
        json!({"gap_tolerance_mm": 1e-3}),
    ));
    assert!(!gap["gap"].is_null());
    assert!(gap["workUsed"].as_u64().unwrap() > 0);
    for op in [
        "tool_pair_intervals",
        "first_tool_pair_contact",
        "last_tool_pair_contact",
        "tool_contact_duration",
        "longest_tool_contact",
        "peak_tool_pair_count",
        "simultaneous_tool_duration",
        "simultaneous_tool_windows",
        "peak_tool_contacts",
    ] {
        expect_reply(with(op, json!({"progress_tolerance": 1e-2})));
    }
    // A query at a fixed time publishes the contact pair set.
    expect_reply(with(
        "tool_pairs_at_time",
        json!({"time": 0.5, "progress_tolerance": 1e-2}),
    ));
    // Too few tools are refused.
    let reply = run(json!({
        "op": "minimum_tool_pair_gap",
        "curves": [to_value(&first).unwrap()],
        "windows": [[0.0, 1.0]],
        "durations": [1.0],
        "start_times": [0.0],
        "radii_mm": [0.1],
        "gap_tolerance_mm": 1e-3,
        "max_cells": 10_000,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}

#[test]
fn variable_radius_clearance_requests_publish_gaps() {
    let line = line3([0., 0., 0.], [1., 0., 0.]);
    let curve = to_value(&line).unwrap();
    for op in [
        "variable_sphere_clearance",
        "minimum_variable_sphere_gap",
        "variable_scene_clearance",
        "minimum_variable_scene_gap",
        "profiled_scene_clearance",
        "minimum_profiled_scene_gap",
    ] {
        let mut request = json!({
            "op": op,
            "curve": curve,
            "domain": [0.0, 1.0],
            "spheres": [[0.5, 1.0, 0.0, 0.2]],
            "obstacles": [[0.5, 1.0, 0.0, 0.2]],
            "tool_radii": [0.1, 0.2],
            "radius_profile": [[0.0, 0.1], [1.0, 0.2]],
            "parameter_tolerance": 1e-3,
            "gap_tolerance_mm": 1e-3,
            "max_cells": 10_000,
        });
        if op.starts_with("minimum_") {
            request
                .as_object_mut()
                .unwrap()
                .remove("parameter_tolerance");
        } else {
            request.as_object_mut().unwrap().remove("gap_tolerance_mm");
        }
        expect_reply(request);
    }
}
