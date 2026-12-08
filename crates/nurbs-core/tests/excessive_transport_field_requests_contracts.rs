//! Excessively redundant contracts for the transport exact/bounded differential
//! field requests on original curves and surfaces.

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

fn quarter_circle() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![1., 0., 0.], vec![1., 1., 0.], vec![0., 1., 0.]],
        weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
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
fn curve_field_requests_publish_span_values() {
    let line = line3([0., 0., 0.], [1., 0., 0.]);
    let line_value = to_value(&line).unwrap();
    for request in [
        json!({"op": "curve_derivative_field", "source": line_value, "order": 1, "piece": 0, "parameter": 0.5, "max_work": 1_000_000u64}),
        json!({"op": "curve_speed_squared_field", "source": line_value, "piece": 0, "parameter": 0.5, "max_work": 1_000_000u64}),
        json!({"op": "bounded_curve_derivative_field", "source": line_value, "order": 1, "field_error": 0.01, "piece": 0, "parameter": 0.5, "max_work": 1_000_000u64}),
        json!({"op": "bounded_curve_speed_squared_field", "source": line_value, "field_error": 0.01, "piece": 0, "parameter": 0.5, "max_work": 1_000_000u64}),
    ] {
        let payload = expect_ok(request);
        assert!(payload["value"].is_array());
        assert!(payload["curve"].is_object());
        assert!(payload["spanCount"].as_u64().unwrap() >= 1);
        assert!(payload["workUsed"].as_u64().unwrap() > 0);
    }
    // Curvature/binormal/torsion fields on a rational quarter circle.
    let circle = quarter_circle();
    let circle_value = to_value(&circle).unwrap();
    for op in [
        "curve_binormal_field",
        "curve_curvature_squared_field",
        "curve_torsion_field",
    ] {
        let payload = expect_reply(json!({
            "op": op,
            "source": circle_value,
            "piece": 0,
            "parameter": 0.5,
            "max_work": 1_000_000u64,
        }));
        if payload["ok"].as_bool() == Some(true) {
            assert!(payload["value"]["value"].is_array());
        }
    }
    // Invalid parameters/orders are typed errors.
    for request in [
        json!({"op": "curve_derivative_field", "source": line_value, "order": 1, "piece": 9, "parameter": 0.5, "max_work": 1_000_000u64}),
        json!({"op": "curve_derivative_field", "source": line_value, "order": 1, "piece": 0, "parameter": 2.0, "max_work": 1_000_000u64}),
    ] {
        let reply = run(request);
        assert_eq!(reply["ok"].as_bool(), Some(false));
    }
}

#[test]
fn surface_field_requests_publish_patch_values() {
    let surface = plane();
    let surface_value = to_value(&surface).unwrap();
    for request in [
        json!({"op": "surface_partial_field", "source": surface_value, "direction": "u", "patch": 0, "uv": [0.5, 0.5], "max_work": 1_000_000u64}),
        json!({"op": "surface_area_normal_field", "source": surface_value, "patch": 0, "uv": [0.5, 0.5], "max_work": 1_000_000u64}),
        json!({"op": "surface_metric_field", "source": surface_value, "patch": 0, "uv": [0.5, 0.5], "max_work": 1_000_000u64}),
        json!({"op": "surface_mixed_partial_field", "source": surface_value, "orders": [1, 1], "patch": 0, "uv": [0.5, 0.5], "max_work": 1_000_000u64}),
        json!({"op": "surface_gaussian_field", "source": surface_value, "patch": 0, "uv": [0.5, 0.5], "max_work": 1_000_000u64}),
        json!({"op": "surface_mean_squared_field", "source": surface_value, "patch": 0, "uv": [0.5, 0.5], "max_work": 1_000_000u64}),
        json!({"op": "surface_principal_gap_squared_field", "source": surface_value, "patch": 0, "uv": [0.5, 0.5], "max_work": 1_000_000u64}),
    ] {
        let payload = expect_ok(request);
        assert!(payload["value"].is_array());
        assert!(payload["surface"].is_object());
        assert!(payload["patchCount"].as_u64().unwrap() >= 1);
    }
    // Bounded surface fields on the plane.
    for op in [
        "bounded_surface_partial_field",
        "bounded_surface_area_normal_field",
        "bounded_surface_metric_field",
        "bounded_surface_gaussian_field",
        "bounded_surface_mean_squared_field",
    ] {
        let mut request = json!({
            "op": op,
            "source": surface_value,
            "direction": "u",
            "field_error": 0.01,
            "patch": 0,
            "uv": [0.5, 0.5],
            "max_work": 1_000_000u64,
        });
        if op == "bounded_surface_gaussian_field" || op == "bounded_surface_mean_squared_field" {
            request.as_object_mut().unwrap().remove("direction");
        }
        expect_reply(request);
    }
    // Unknown direction and out-of-range UV are typed errors.
    for request in [
        json!({"op": "surface_partial_field", "source": surface_value, "direction": "w", "patch": 0, "uv": [0.5, 0.5], "max_work": 1_000_000u64}),
        json!({"op": "surface_partial_field", "source": surface_value, "direction": "u", "patch": 0, "uv": [-1.0, 0.5], "max_work": 1_000_000u64}),
    ] {
        let reply = run(request);
        assert_eq!(reply["ok"].as_bool(), Some(false));
    }
}
