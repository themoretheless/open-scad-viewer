//! Excessively redundant contracts for the transport differential-query and
//! surface-edit operation handlers.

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
fn differential_query_handlers_publish_reports() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let target = line3([1., 0., 0.], [2., 0., 0.]);
    let first_value = to_value(&first).unwrap();
    let target_value = to_value(&target).unwrap();
    // Continuity join and self contacts.
    let join = expect_ok(json!({
        "op": "curve_join_continuity",
        "curve": first_value,
        "target": target_value,
        "source_end": "end",
        "target_end": "start",
        "tolerance_mm": 1e-6,
        "tangent_tolerance": 1e-6,
        "curvature_tolerance_per_mm": 1e-6,
    }));
    assert!(!join.is_null());
    let contacts = expect_ok(json!({
        "op": "curve_self_contacts",
        "curve": first_value,
        "tolerance_mm": 1e-6,
        "max_cells": 10_000,
        "max_pairs": 10_000,
    }));
    assert_eq!(contacts["status"].as_str(), Some("absent"));
    // Surface regularity and differentials.
    let regularity = expect_ok(json!({
        "op": "surface_span_regularity",
        "surface": to_value(&plane()).unwrap(),
        "max_cells": 10_000,
    }));
    assert!(regularity["cells"].as_u64().unwrap() >= 1);
    let torsion = expect_ok(json!({
        "op": "curve_curvature_torsion",
        "curve": first_value,
        "parameter": 0.5,
        "query_side": "automatic",
    }));
    assert!(!torsion["tangent"].is_null());
    let principal = expect_ok(json!({
        "op": "surface_principal_curvatures",
        "surface": to_value(&plane()).unwrap(),
        "uv": [0.5, 0.5],
        "u_side": "automatic",
        "v_side": "automatic",
    }));
    assert!(!principal["principalPerMm"].is_null());
    // Nearest-point and distance queries.
    for request in [
        json!({"op": "curve_nearest_point", "geometry": first_value, "point": [0.5, 1.0, 0.0], "toleranceMm": 1e-6, "maxCells": 10_000}),
        json!({"op": "surface_nearest_point", "geometry": to_value(&plane()).unwrap(), "point": [0.5, 0.5, 1.0], "toleranceMm": 1e-6, "maxCells": 10_000}),
        json!({"op": "curve_surface_distance", "a": first_value, "b": to_value(&plane()).unwrap(), "toleranceMm": 1e-6, "maxCells": 10_000}),
    ] {
        expect_reply(request);
    }
    // Invalid endpoint selector is a typed error.
    let reply = run(json!({
        "op": "curve_join_continuity",
        "curve": first_value,
        "target": target_value,
        "source_end": "middle",
        "target_end": "start",
        "tolerance_mm": 1e-6,
        "tangent_tolerance": 1e-6,
        "curvature_tolerance_per_mm": 1e-6,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}

#[test]
fn surface_edit_handlers_publish_geometry() {
    let surface = plane();
    let surface_value = to_value(&surface).unwrap();
    // Weight edits, evaluation and validation.
    let edited = expect_ok(json!({
        "op": "surface_edit_weights",
        "surface": surface_value,
        "edits": [{"u": 0, "v": 0, "weight": 2.0}],
    }));
    assert!(!edited.is_null());
    let evaluation = expect_ok(json!({
        "op": "surface_evaluate",
        "surface": surface_value,
        "u": 0.5,
        "v": 0.5,
    }));
    assert!(!evaluation.is_null());
    // Validation publishes an ok envelope; its payload may be empty.
    let validation = expect_ok(json!({
        "op": "surface_validate",
        "surface": surface_value,
    }));
    let _ = validation;
    // Knot insertion/removal and degree reduction lanes.
    for request in [
        json!({"op": "surface_exact_insert_knot", "surface": surface_value, "axis": "u", "parameter": 0.5, "count": 1, "max_work": 1_000_000u64}),
        json!({"op": "surface_exact_remove_knot", "surface": surface_value, "axis": "u", "parameter": 0.5, "max_work": 1_000_000u64}),
        json!({"op": "surface_exact_reduce_degree", "surface": surface_value, "axis": "u", "max_work": 1_000_000u64}),
        json!({"op": "surface_cancel_factor", "surface": surface_value, "axis": "u", "max_work": 1_000_000u64}),
        json!({"op": "surface_insert", "surface": surface_value, "axis": "u", "u": 0.5, "count": 1}),
        json!({"op": "surface_elevate", "surface": surface_value, "axis": "u", "count": 1}),
    ] {
        expect_reply(request);
    }
    // Unknown axis is a typed error.
    let reply = run(json!({
        "op": "surface_exact_insert_knot",
        "surface": surface_value,
        "axis": "w",
        "parameter": 0.5,
        "count": 1,
        "max_work": 1_000_000u64,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}
