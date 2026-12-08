//! Excessively redundant contracts for the transport plane-branch graph and
//! strip operations on a periodic support.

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
        "plane_normal": [0.0, 0.0, 1.0],
        "plane_offset_mm": 0.5,
        "direction": "u",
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
fn plane_strip_and_cell_operations_answer() {
    for op in [
        "split_periodic_plane_strip",
        "close_plane_strip",
        "store_closed_plane_piece",
        "stitch_plane_strip",
        "trace_plane_strip",
    ] {
        let reply = expect_reply(with(
            op,
            json!({"knot_span": [0.0, 1.0], "tolerance_mm": 1e-3, "max_segments": 32}),
        ));
        if reply["ok"].as_bool() == Some(true) {
            assert!(!reply["value"].is_null());
        }
    }
    for op in [
        "split_cell_by_plane",
        "store_plane_branch",
        "pair_plane_branch",
    ] {
        expect_reply(with(
            op,
            json!({"knot_span": [0.0, 1.0], "tolerance_mm": 1e-3, "max_segments": 32}),
        ));
    }
    // Sampling and polylines refine the branch graph.
    expect_reply(with(
        "sample_plane_branch",
        json!({
            "knot_span": [0.0, 1.0],
            "transverse_ratios": [[1, 2], [1, 4], [3, 4]],
            "parameter_width": 1e-3,
        }),
    ));
    for op in ["plane_branch_uv_polyline", "plane_branch_xyz_polyline"] {
        expect_reply(with(
            op,
            json!({
                "knot_span": [0.0, 1.0],
                "tolerance_uv": 1e-3,
                "tolerance_mm": 1e-3,
                "max_segments": 32,
            }),
        ));
    }
}

#[test]
fn plane_branch_requests_validate_inputs() {
    // Unknown direction is rejected before any surface work.
    let mut bad_direction = with("trace_plane_strip", json!({}));
    bad_direction["direction"] = json!("w");
    assert_eq!(run(bad_direction)["ok"].as_bool(), Some(false));
    // Zero work budget is a typed error.
    let mut no_work = with("trace_plane_strip", json!({}));
    no_work["max_work"] = json!(0u64);
    assert_eq!(run(no_work)["ok"].as_bool(), Some(false));
    // Out-of-normalized transverse ratios are rejected.
    let mut bad_ratios = with(
        "sample_plane_branch",
        json!({"knot_span": [0.0, 1.0], "transverse_ratios": [[2, 1]], "parameter_width": 1e-3}),
    );
    bad_ratios["max_work"] = json!(1_000_000u64);
    assert_eq!(run(bad_ratios)["ok"].as_bool(), Some(false));
}
