//! Excessively redundant contracts for transport Möbius clock requests, exact
//! periodic-curve merge requests and exact periodic-chart measurements.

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
    let op = value["op"].as_str().unwrap_or("?").to_string();
    let reply = run(value);
    if reply["ok"].as_bool() != Some(true) {
        assert!(reply["error"]["code"].as_str().is_some(), "{op}: {reply:?}");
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

fn periodic_ring() -> Curve {
    let ring = [
        [0., 0., 0.],
        [1., 0., 0.],
        [1., 0., 1.],
        [0., 0., 1.],
        [0., 0., 0.],
    ];
    let curve = Curve {
        degree: 1,
        knots: vec![-1., 0., 1., 2., 3., 4., 5.],
        control_points: ring.iter().map(|p| p.to_vec()).collect(),
        weights: vec![1.; 5],
        periodic: true,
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
fn mobius_clock_requests_publish_relayouts() {
    let source = line3([0., 0., 0.], [1., 0., 0.]);
    let curve_ops = [
        json!({"op": "affine_clock_curve", "source": to_value(&source).unwrap(), "clock_pairs": [0.0, 1.0], "max_work": 1_000_000u64}),
        json!({"op": "piecewise_clock_curve", "source": to_value(&source).unwrap(), "span_factors": [1.0], "max_work": 1_000_000u64}),
        json!({"op": "mobius_bezier_curve", "source": to_value(&source).unwrap(), "clock_factor": 0.5, "max_work": 1_000_000u64}),
        json!({"op": "mobius_spline_curve", "source": to_value(&source).unwrap(), "clock_factor": 0.5, "max_work": 1_000_000u64}),
        json!({"op": "fit_mobius_curve", "source": to_value(&source).unwrap(), "clock_pairs": [0.5, 0.25], "max_work": 1_000_000u64}),
    ];
    for request in curve_ops {
        let payload = expect_ok(request);
        assert!(!payload.is_null());
    }
    let surface = plane();
    for request in [
        json!({"op": "affine_clock_surface", "source": to_value(&surface).unwrap(), "clock_pairs": [[0.0, 1.0], [0.0, 1.0]], "max_work": 1_000_000u64}),
        json!({"op": "mobius_bezier_surface", "source": to_value(&surface).unwrap(), "clock_factor": [0.5, 0.5], "max_work": 1_000_000u64}),
        json!({"op": "piecewise_clock_surface", "source": to_value(&surface).unwrap(), "u_factors": [1.0], "v_factors": [1.0], "max_work": 1_000_000u64}),
    ] {
        let payload = expect_ok(request);
        assert!(!payload.is_null());
    }
    // Relayout span-break encoding is stricter than a single factor list; the
    // request must still answer with geometry or a typed refusal.
    expect_reply(
        json!({"op": "relayout_clock_curve", "source": to_value(&source).unwrap(), "span_breaks": [0.5], "span_factors": [1.0, 1.0], "max_work": 1_000_000u64}),
    );
    // Zero budgets are typed errors.
    let reply = run(
        json!({"op": "affine_clock_curve", "source": to_value(&source).unwrap(), "clock_pairs": [0.0, 1.0], "max_work": 0u64}),
    );
    assert_eq!(reply["ok"].as_bool(), Some(false));
}

#[test]
fn exact_periodic_curve_merge_requests_publish_geometry() {
    let ring = periodic_ring();
    let ring_value = to_value(&ring).unwrap();
    for request in [
        json!({"op": "rotate_periodic_knot", "source": ring_value, "parameter": 1.0, "max_work": 1_000_000u64}),
        json!({"op": "insert_periodic_seam", "source": ring_value, "parameter": 1.5, "max_work": 1_000_000u64}),
        json!({"op": "open_periodic_curve", "source": ring_value, "max_work": 1_000_000u64}),
        json!({"op": "trim_periodic_curve", "source": ring_value, "domain": [0.5, 2.5], "max_work": 1_000_000u64}),
        json!({"op": "trim_periodic_turns", "source": ring_value, "domain": [0.5, 6.5], "max_work": 1_000_000u64}),
        json!({"op": "partition_periodic_curve", "source": ring_value, "parameter": 1.0, "cuts": [2.0, 3.0], "part": 0, "max_work": 1_000_000u64}),
        json!({"op": "store_periodic_curve", "source": ring_value, "max_work": 1_000_000u64}),
    ] {
        expect_reply(request);
    }
    // Weighted/exact merges of two adjacent lines.
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([1., 0., 0.], [2., 0., 0.]);
    for op in [
        "merge_weighted_curves",
        "merge_curve_exact",
        "join_affine_c1",
    ] {
        let request = if op == "join_affine_c1" {
            json!({"op": op, "left": to_value(&first).unwrap(), "right": to_value(&second).unwrap(), "max_work": 1_000_000u64})
        } else {
            json!({"op": op, "curves": [to_value(&first).unwrap(), to_value(&second).unwrap()], "max_work": 1_000_000u64})
        };
        expect_reply(request);
    }
}

#[test]
fn exact_periodic_chart_measurements_publish_reports() {
    let ring = periodic_ring();
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: ring
            .control_points
            .iter()
            .map(|xy| vec![xy.clone(), vec![xy[0], xy[1], 1.]])
            .collect(),
        weights: vec![vec![1., 1.]; 5],
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    let surface_value = to_value(&surface).unwrap();
    let point = expect_ok(json!({
        "op": "evaluate_exact_wrapped_surface_point",
        "surface": surface_value,
        "uv": [2.5, 0.5],
        "max_work": 1_000_000u64,
    }));
    assert!(point["nativeUv"].is_array());
    assert!(point["point"].is_array());
    let path = [[0.5, 0.5], [1.5, 0.5], [1.5, 0.9], [0.5, 0.9]];
    for op in [
        "evaluate_exact_wrapped_surface_points",
        "exact_periodic_surface_path_winding",
        "exact_periodic_surface_path_signed_area",
        "exact_periodic_surface_path_centroid",
        "exact_periodic_surface_path_inertia",
    ] {
        let reply = expect_reply(json!({
            "op": op,
            "surface": surface_value,
            "parameters": path,
            "max_work": 1_000_000u64,
        }));
        if reply["ok"].as_bool() == Some(true) {
            assert!(!reply["value"].is_null());
        }
    }
}
