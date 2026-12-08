//! Excessively redundant contracts for transport schedule/synchronized
//! clearance, orientation travel, spatial contour distance, planar path
//! selection and exact wire moment handlers.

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

fn ring(cx: f64) -> Curve {
    let points = [[cx, 0.], [cx + 1., 0.], [cx + 1., 1.], [cx, 1.], [cx, 0.]];
    let curve = Curve {
        degree: 1,
        knots: vec![-1., 0., 1., 2., 3., 4., 5.],
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; 5],
        periodic: true,
    };
    curve.validate().unwrap();
    curve
}

fn square_wire() -> Vec<Curve> {
    vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]
}

#[test]
fn scheduled_and_synchronized_clearance_answers() {
    let first = line2([0., 0.], [1., 0.]);
    let second = line2([0., 1.], [1., 1.]);
    let curves = json!([to_value(&first).unwrap(), to_value(&second).unwrap()]);
    for op in ["minimum_scheduled_gap", "minimum_held_gap"] {
        expect_reply(json!({
            "op": op,
            "curves": curves,
            "windows": [[0.0, 1.0], [0.0, 1.0]],
            "durations": [1.0, 1.0],
            "start_times": [0.0, 0.2],
            "radii_mm": [0.1, 0.1],
            "gap_tolerance_mm": 1e-3,
            "max_cells": 10_000,
        }));
    }
    for op in ["scheduled_contact_intervals", "held_contact_intervals"] {
        expect_reply(json!({
            "op": op,
            "curves": curves,
            "windows": [[0.0, 1.0], [0.0, 1.0]],
            "durations": [1.0, 1.0],
            "start_times": [0.0, 0.2],
            "radii_mm": [0.1, 0.1],
            "progress_tolerance": 1e-3,
            "max_cells": 10_000,
        }));
    }
    expect_reply(json!({
        "op": "minimum_synchronized_gap",
        "curves": curves,
        "domain": [0.0, 1.0],
        "radii_mm": [0.1, 0.1],
        "gap_tolerance_mm": 1e-3,
        "max_cells": 10_000,
    }));
    expect_reply(json!({
        "op": "synchronized_contact_intervals",
        "curves": curves,
        "domain": [0.0, 1.0],
        "radii_mm": [0.1, 0.1],
        "parameter_tolerance": 1e-3,
        "max_cells": 10_000,
    }));
}

#[test]
fn orientation_and_spatial_contour_queries_answer() {
    let heading = line2([1., 0.], [1., 1.]);
    let reference = line2([1., 0.], [0.5, 0.5]);
    expect_reply(json!({
        "op": "angular_travel",
        "curve": to_value(&heading).unwrap(),
        "domain": [0.0, 1.0],
        "parameter_tolerance": 1e-3,
        "max_cells": 10_000,
    }));
    expect_reply(json!({
        "op": "relative_angular_travel",
        "curves": [to_value(&heading).unwrap(), to_value(&reference).unwrap()],
        "domain": [0.0, 1.0],
        "parameter_tolerance": 1e-3,
        "max_cells": 10_000,
    }));
    let first = ring(0.);
    let second = ring(2.);
    let curves = json!([to_value(&first).unwrap(), to_value(&second).unwrap()]);
    expect_reply(json!({
        "op": "closest_spatial_contours",
        "curves": curves,
        "tolerance_mm": 1e-3,
        "max_cells": 10_000,
    }));
    expect_reply(json!({
        "op": "inspect_spatial_clearances",
        "curves": curves,
        "minimum_mm": 0.5,
        "tolerance_mm": 1e-3,
        "max_cells": 10_000,
    }));
    expect_reply(json!({
        "op": "prove_spatial_clearance_along",
        "curves": curves,
        "normal": [1.0, 0.0, 0.0],
        "minimum_mm": 0.5,
    }));
    let third = ring(4.);
    expect_reply(json!({
        "op": "spatial_contour_sets_distance",
        "curves": [to_value(&first).unwrap(), to_value(&second).unwrap(), to_value(&third).unwrap()],
        "first_count": 1,
        "tolerance_mm": 1e-3,
        "max_cells": 10_000,
    }));
}

#[test]
fn planar_path_and_wire_moment_queries_answer() {
    let wire = square_wire();
    let curves = to_value(&wire).unwrap();
    expect_reply(json!({
        "op": "planar_toolpath_edge",
        "curves": curves,
        "tool_radius_mm": 0.1,
        "stock_mm": 0.05,
        "stepover_mm": 0.1,
        "passes": 1,
        "tolerance_mm": 1e-3,
        "piece": 0,
        "pass_index": 0,
    }));
    expect_reply(json!({
        "op": "clean_offset_boundary",
        "curves": curves,
        "piece": 0,
        "component": 0,
        "even_odd": false,
        "distance_mm": 0.25,
        "max_pairs": 1000,
        "max_edges": 1000,
        "max_checks": 1000,
    }));
    expect_reply(json!({
        "op": "exact_wire_area",
        "outer": curves,
        "max_work": 1_000_000u64,
    }));
    expect_reply(json!({
        "op": "bound_wire_moments",
        "outer": curves,
        "holes": [],
        "chart_origin": [0.0, 0.0],
        "moment_tolerances": [1e-6, 1e-6, 1e-6],
        "max_cells": 10_000,
    }));
    expect_reply(json!({
        "op": "exact_wire_inertia",
        "outer": curves,
        "holes": [],
        "max_work": 1_000_000u64,
    }));
}
