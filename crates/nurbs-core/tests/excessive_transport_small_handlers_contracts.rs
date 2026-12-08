//! Excessively redundant contracts for small transport handlers: routed tubes,
//! arc metrology, signed shell volume and surface interpolation error.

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
fn routed_tube_clearances_are_typed() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([0., 1., 0.], [1., 1., 0.]);
    let pair = expect_ok(json!({
        "op": "routed_tube_pair",
        "curves": [to_value(&first).unwrap(), to_value(&second).unwrap()],
        "radii_mm": [0.2, 0.2],
        "max_cells": 10_000,
        "tolerance_mm": 1e-3,
    }));
    assert!(!pair["signed_margin_mm"].is_null());
    assert!(!pair["distance_mm"].is_null());
    assert!(pair["cells"].as_u64().unwrap() > 0);
    assert!(pair["converged"].is_boolean());
    // Bundles accept more than two centerlines.
    let third = line3([0., 2., 0.], [1., 2., 0.]);
    let bundle = expect_ok(json!({
        "op": "routed_tube_bundle",
        "curves": [to_value(&first).unwrap(), to_value(&second).unwrap(), to_value(&third).unwrap()],
        "radii_mm": [0.2, 0.2, 0.2],
        "max_cells": 10_000,
        "tolerance_mm": 1e-3,
    }));
    assert!(!bundle["signed_margin_mm"].is_null());
    assert!(!bundle["witness_pair"].is_null());
    // Mismatched radii and single centerline are typed errors.
    assert_eq!(
        run(json!({
            "op": "routed_tube_pair",
            "curves": [to_value(&first).unwrap(), to_value(&second).unwrap()],
            "radii_mm": [0.2],
            "max_cells": 10_000,
            "tolerance_mm": 1e-3,
        }))["ok"]
            .as_bool(),
        Some(false)
    );
}

#[test]
fn arc_metrology_and_interpolation_errors_answer() {
    let curve = line3([0., 0., 0.], [1., 0., 0.]);
    let length = expect_ok(json!({
        "op": "curve_length_bounds",
        "curve": to_value(&curve).unwrap(),
        "tolerance_mm": 1e-3,
        "max_cells": 10_000,
    }));
    assert!(!length["valueMm"].is_null());
    assert!(!length["boundsMm"].is_null());
    expect_reply(json!({
        "op": "curve_station_at_length",
        "curve": to_value(&curve).unwrap(),
        "distance_mm": 0.5,
        "tolerance_mm": 1e-3,
        "max_cells": 10_000,
    }));
    expect_reply(json!({
        "op": "curve_divide_by_length",
        "curve": to_value(&curve).unwrap(),
        "segments": 3,
        "tolerance_mm": 1e-3,
        "max_cells": 10_000,
    }));
    let area = expect_ok(json!({
        "op": "surface_area_bounds",
        "surface": to_value(&plane()).unwrap(),
        "tolerance_mm2": 1e-3,
        "max_cells": 10_000,
    }));
    assert!(!area["valueMm2"].is_null());
    // Surface interpolation error lanes.
    let cell = expect_ok(json!({
        "op": "surface_cell_interpolation_error",
        "surface": to_value(&plane()).unwrap(),
        "uv_domain": [[0.0, 1.0], [0.0, 1.0]],
        "max_cells": 4096,
    }));
    assert!(!cell["interpolationUpperMm"].is_null());
    expect_reply(json!({
        "op": "surface_triangle_interpolation_error",
        "surface": to_value(&plane()).unwrap(),
        "triangle_uv": [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        "vertices": [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        "max_cells": 4096,
    }));
    expect_reply(json!({
        "op": "surface_grid_interpolation_error",
        "surface": to_value(&plane()).unwrap(),
        "u_lines": [0.0, 0.5, 1.0],
        "v_lines": [0.0, 0.5, 1.0],
        "vertices": [[0.0, 0.0, 0.0]],
        "max_cells": 4096,
    }));
}

#[test]
fn signed_shell_volume_is_typed() {
    // Two opposite planes supply an oriented (caller-shell) volume envelope.
    let lower = {
        let mut surface = plane();
        surface.control_points[1][1][1] = 1.;
        surface
    };
    let upper = {
        let mut surface = plane();
        for row in &mut surface.control_points {
            for point in row {
                point[2] = 1.;
            }
        }
        surface
    };
    let value = expect_ok(json!({
        "op": "signed_shell_volume",
        "surfaces": [to_value(&lower).unwrap(), to_value(&upper).unwrap()],
        "reversed_faces": [1],
        "tolerance_mm3": 1e-3,
        "max_cells": 10_000,
    }));
    assert!(value["signedVolumeMm3"].is_number());
    assert!(!value["boundsMm3"].is_null());
    assert_eq!(value["shellClosure"].as_str(), Some("caller-supplied"));
    assert_eq!(value["faceCount"].as_u64(), Some(2));
    // Out-of-range reversed index is a typed error.
    assert_eq!(
        run(json!({
            "op": "signed_shell_volume",
            "surfaces": [to_value(&lower).unwrap()],
            "reversed_faces": [3],
            "tolerance_mm3": 1e-3,
            "max_cells": 10_000,
        }))["ok"]
            .as_bool(),
        Some(false)
    );
}
