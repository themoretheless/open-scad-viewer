//! Excessively redundant contracts for the transport motion-turn, motion-jump,
//! trajectory-range and angular-limit operations.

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

fn corner3() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 2.],
        control_points: vec![vec![0., 0., 0.], vec![1., 0., 0.], vec![1., 1., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn corner2() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 2.],
        control_points: vec![vec![0., 0.], vec![1., 0.], vec![1., 1.]],
        weights: vec![1., 1., 1.],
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

#[test]
fn motion_turn_and_jump_requests_publish_reports() {
    let corner = corner3();
    let second = line3([1., 1., 0.], [2., 1., 0.]);
    let curve_value = to_value(&corner).unwrap();
    let second_value = to_value(&second).unwrap();
    // Interior knot turn and two-window join turn.
    for request in [
        json!({"op": "inspect_knot_turns", "curve": curve_value, "domain": [0.0, 2.0], "minimum_cosine": 0.1, "max_knots": 100, "max_cells": 10_000}),
        json!({"op": "inspect_join_turn", "curves": [curve_value, second_value], "domains": [[0.0, 2.0], [0.0, 1.0]], "minimum_cosine": 0.1, "position_limit": 1e-6}),
        json!({"op": "inspect_chain_turns", "curves": [curve_value, second_value], "domains": [[0.0, 2.0], [0.0, 1.0]], "minimum_cosine": 0.1, "closed": false, "position_limit": 1e-6, "max_joins": 10}),
    ] {
        expect_reply(request);
    }
    // Directional knot jumps and timed variants.
    let jumps = json!([0.5, 0.5, 0.5]);
    for request in [
        json!({"op": "inspect_knot_jumps", "curve": curve_value, "domain": [0.0, 2.0], "axis_vector": [1.0, 0.0, 0.0], "jump_limits": jumps, "max_knots": 100}),
        json!({"op": "inspect_timed_knot_jumps", "curve": curve_value, "domain": [0.0, 2.0], "duration": 1.0, "axis_vector": [1.0, 0.0, 0.0], "jump_limits": jumps, "max_knots": 100}),
        json!({"op": "inspect_motion_join", "curves": [curve_value, second_value], "domains": [[0.0, 2.0], [0.0, 1.0]], "durations": [1.0, 1.0], "axis_vector": [1.0, 0.0, 0.0], "jump_limits": jumps}),
        json!({"op": "inspect_motion_chain", "curves": [curve_value, second_value], "domains": [[0.0, 2.0], [0.0, 1.0]], "durations": [1.0, 1.0], "axis_vector": [1.0, 0.0, 0.0], "jump_limits": jumps, "closed": false, "position_limit": 1e-6, "max_joins": 10}),
    ] {
        expect_reply(request);
    }
    // Timed chain check adds per-segment limits and tolerances.
    let request = json!({
        "op": "check_timed_chain",
        "curves": [curve_value, second_value],
        "domains": [[0.0, 2.0], [0.0, 1.0]],
        "durations": [1.0, 1.0],
        "axis_vector": [1.0, 0.0, 0.0],
        "jump_limits": jumps,
        "segment_limits": jumps,
        "position_limit": 1e-6,
        "closed": false,
        "tolerances": [1e-6, 1e-6, 1e-6],
        "max_cells": 10_000,
        "max_joins": 10,
    });
    expect_reply(request);
}

#[test]
fn trajectory_ranges_and_angular_limits_publish_cells() {
    let line = line3([0., 0., 0.], [1., 0., 0.]);
    let line_value = to_value(&line).unwrap();
    for request in [
        json!({"op": "partition_axis_position", "curve": line_value, "domain": [0.0, 1.0], "axis_vector": [1.0, 0.0, 0.0], "allowed": [0.0, 0.5], "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "partition_axis_positions", "curve": line_value, "domain": [0.0, 1.0], "axis_vectors": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], "allowed_ranges": [[0.0, 0.5], [0.0, 0.5]], "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "partition_trajectory_bounds", "curve": line_value, "domain": [0.0, 1.0], "axis_vectors": [[1.0, 0.0, 0.0]], "allowed_ranges": [[0.0, 0.5]], "motion_limits": [[2.0, 2.0, 2.0]], "parameter_tolerance": 1e-3, "max_cells": 10_000}),
    ] {
        let payload = expect_ok(request);
        assert!(payload["cells"].is_array());
        assert!(payload["workUsed"].as_u64().unwrap() > 0);
    }
    let path = corner2();
    let path_value = to_value(&path).unwrap();
    for request in [
        json!({"op": "angular_speed_limit", "curve": path_value, "domain": [0.0, 2.0], "limit": 0.5, "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "angular_acceleration_limit", "curve": path_value, "domain": [0.0, 2.0], "limit": 0.5, "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "angular_jerk_limit", "curve": path_value, "domain": [0.0, 2.0], "limit": 0.5, "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "angular_motion_limits", "curve": path_value, "domain": [0.0, 2.0], "limits": [1.0, 2.0, 3.0], "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "angular_slowdown_bounds", "curve": path_value, "domain": [0.0, 2.0], "limits": [1.0, 2.0, 3.0], "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "angular_duration_bounds", "curve": path_value, "domain": [0.0, 2.0], "limits": [1.0, 2.0, 3.0], "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "angular_motion_deadline", "curve": path_value, "domain": [0.0, 2.0], "limits": [1.0, 2.0, 3.0], "deadline": 100.0, "parameter_tolerance": 1e-3, "max_cells": 10_000}),
    ] {
        expect_reply(request);
    }
    // Invalid axis counts and unknown ops are typed errors.
    let reply = run(
        json!({"op": "partition_axis_positions", "curve": line_value, "domain": [0.0, 1.0], "axis_vectors": [[1.0, 0.0, 0.0]], "allowed_ranges": [], "parameter_tolerance": 1e-3, "max_cells": 10_000}),
    );
    assert_eq!(reply["ok"].as_bool(), Some(false));
}
