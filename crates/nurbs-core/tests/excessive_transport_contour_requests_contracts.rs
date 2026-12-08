//! Excessively redundant contracts for the transport planar-contour fill,
//! property, nesting and obstacle-distance operations.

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

fn square_loop() -> Curve {
    let points = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 4., 4.],
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; 5],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn offset_square_loop() -> Curve {
    let points = [[1., 1.], [2., 1.], [2., 2.], [1., 2.], [1., 1.]];
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 4., 4.],
        control_points: points.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; 5],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn base() -> Value {
    let curve = to_value(&square_loop()).unwrap();
    json!({
        "curves": [curve],
        "parameter_tolerance": 1e-3,
        "distance_tolerance_mm": 1e-3,
        "max_cells": 10_000,
        "even_odd": false,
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
fn contour_fill_and_distance_requests_publish_reports() {
    let curve = to_value(&square_loop()).unwrap();
    let offset_curve = to_value(&offset_square_loop()).unwrap();
    for request in [
        json!({"op": "orientation_winding", "curve": offset_curve, "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "curve_winding_at_point", "curve": curve, "point": [0.5, 0.5], "parameter_tolerance": 1e-3, "max_cells": 10_000}),
        json!({"op": "curve_winding_over_box", "curve": curve, "bounds": [[0.4, 0.4], [0.6, 0.6]], "parameter_tolerance": 1e-3, "max_cells": 10_000}),
    ] {
        let payload = expect_ok(request);
        assert!(!payload["winding"].is_null());
        assert!(payload["workUsed"].as_u64().unwrap() > 0);
    }
    // Fill classification at a point and over a box.
    let payload = expect_ok(with("contour_fill_at_point", json!({"point": [0.5, 0.5]})));
    assert_eq!(payload["winding"].as_i64(), Some(1));
    assert_eq!(payload["filled"].as_bool(), Some(true));
    expect_reply(with(
        "contour_fill_over_box",
        json!({"bounds": [[0.4, 0.4], [0.6, 0.6]]}),
    ));
    // Signed fill distances from a point and a box.
    expect_reply(with(
        "signed_contour_distance",
        json!({"point": [0.5, 0.5], "max_distance_cells": 10_000}),
    ));
    expect_reply(with(
        "signed_contour_box_distance",
        json!({"bounds": [[0.4, 0.4], [0.6, 0.6]], "max_distance_cells": 10_000}),
    ));
}

#[test]
fn contour_property_requests_publish_moments() {
    for op in [
        "contour_fill_area",
        "contour_fill_centroid",
        "contour_central_moments",
        "contour_principal_moments",
        "contour_principal_axes",
        "contour_nonzero_area",
        "contour_fill_perimeter",
        "contour_fill_topology",
    ] {
        let payload = expect_ok(with(op, json!({})));
        assert!(!payload.is_null());
    }
    expect_reply(with(
        "contour_boundary_signed_distance",
        json!({"point": [0.5, 0.5]}),
    ));
    expect_reply(with("orient_fill_contour", json!({"piece": 0})));
    // Nesting/hierarchy lanes on the single contour.
    for op in [
        "contour_placement",
        "contour_nesting",
        "contour_hierarchy",
        "contour_fill_orientations",
    ] {
        expect_reply(with(op, json!({"point": [0.5, 0.5]})));
    }
    // Obstacle-distance lanes on the contour.
    for op in [
        "contour_box_distance",
        "contour_disk_distance",
        "contour_capsule_distance",
        "contour_rectangle_distance",
        "planar_contour_sets_distance",
    ] {
        expect_reply(with(
            op,
            json!({"others": [], "contours": [], "point": [2.0, 2.0], "max_distance_cells": 10_000}),
        ));
    }
    // An out-of-range oriented piece is a typed error.
    assert_eq!(
        run(with("orient_fill_contour", json!({"piece": 9})))["ok"].as_bool(),
        Some(false)
    );
}
