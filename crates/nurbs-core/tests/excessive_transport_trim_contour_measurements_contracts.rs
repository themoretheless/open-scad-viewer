//! Excessively redundant contracts for the transport exact periodic trim-input
//! contour measurements.

use nurbs_core::execute;
use nurbs_core::surface::Surface;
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

fn periodic_ring_surface() -> Surface {
    let ring = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: ring
            .iter()
            .map(|xy| vec![vec![xy[0], xy[1], 0.], vec![xy[0], xy[1], 1.]])
            .collect(),
        weights: vec![vec![1., 1.]; 5],
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn base() -> Value {
    json!({
        "surface": to_value(&periodic_ring_surface()).unwrap(),
        "contours": [[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]],
        "contour": 0,
        "max_work": 1_000_000u64,
    })
}

fn with(op: &str, extra: Value) -> Value {
    let mut value = base();
    value["op"] = json!(op);
    for (key, item) in extra.as_object().unwrap() {
        value[key] = item.clone();
    }
    value
}

#[test]
fn contour_length_and_station_requests() {
    // Exact parametric evaluations at the middle of the first segment.
    for op in ["evaluate_input_point", "evaluate_input_tangents"] {
        let payload = expect_reply(with(op, json!({"exact_parameter": "1/2", "segment": 0})));
        if payload["ok"].as_bool() == Some(true) {
            assert!(!payload["value"].is_null());
        }
    }
    for op in ["classify_input_tangent_join", "classify_input_vertex_join"] {
        expect_reply(with(
            op,
            json!({"exact_parameter": "1/2", "segment": 0, "vertex": 1}),
        ));
    }
    // Length and station measurements over the closed input contour.
    let extra = json!({
        "tolerance_mm": 1e-3,
        "parameter_tolerance": 1e-6,
        "max_cells": 10_000,
    });
    for op in [
        "measure_input_contour_length",
        "measure_input_segment_length",
        "measure_input_segment_range_length",
        "measure_input_contour_prefix_lengths",
        "divide_input_contour_by_length",
    ] {
        let mut request = with(op, extra.clone());
        if op == "measure_input_segment_length" {
            request["segment"] = json!(0);
        }
        if op == "measure_input_segment_range_length" {
            request["segment"] = json!(0);
            request["range"] = json!([0.0, 0.5]);
        }
        if op == "divide_input_contour_by_length" {
            request["divisions"] = json!(4);
        }
        expect_reply(request);
    }
    for op in [
        "locate_input_segment_at_length",
        "locate_input_contour_at_lengths",
    ] {
        let mut request = with(op, extra.clone());
        if op == "locate_input_segment_at_length" {
            request["segment"] = json!(0);
            request["distance_mm"] = json!(0.5);
        } else {
            request["distances_mm"] = json!([0.5, 1.0]);
        }
        expect_reply(request);
    }
    // Projected-area lanes.
    for op in [
        "exact_input_contour_projected_area",
        "exact_input_contour_polynomial_projected_area",
        "bound_input_contour_projected_area",
        "bound_input_patch_max_projected_area",
        "bound_input_patch_max_projection_direction",
    ] {
        let mut request = with(
            op,
            json!({"tolerance_mm2": 1e-6, "tolerance_mm": 1e-3, "max_cells": 10_000}),
        );
        if op.starts_with("bound_input_patch") {
            request["patch"] = json!(0);
        }
        expect_reply(request);
    }
    // Contour index out of range and malformed exact parameters are typed errors.
    let mut bad = with(
        "measure_input_contour_length",
        json!({"tolerance_mm": 1e-3, "max_cells": 10_000}),
    );
    bad["contour"] = json!(9);
    assert_eq!(run(bad)["ok"].as_bool(), Some(false));
    let bad_parameter = with(
        "evaluate_input_point",
        json!({"exact_parameter": "one-half", "segment": 0}),
    );
    assert_eq!(run(bad_parameter)["ok"].as_bool(), Some(false));
    // A valid request still answers with a typed error envelope when a required
    // field is missing.
    let mut missing = with("measure_input_contour_length", json!({}));
    missing.as_object_mut().unwrap().remove("max_cells");
    assert_eq!(run(missing)["ok"].as_bool(), Some(false));
}
