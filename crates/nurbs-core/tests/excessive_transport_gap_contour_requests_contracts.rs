//! Excessively redundant contracts for the transport curvature-gap contour
//! request handlers on a flat support.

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

fn base() -> Value {
    json!({
        "surface": to_value(&plane()).unwrap(),
        "knot_span": [0.0, 1.0],
        "gap_level_per_mm2": 0.0,
        "direction": "u",
        "transverse": [0.2, 0.5, 0.8],
        "max_depth": 6,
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
fn gap_contour_request_handlers_answer_on_a_plane() {
    // Edge roots along every boundary with the gap level identically zero.
    for edge in ["u_min", "u_max", "v_min", "v_max"] {
        for level in [0.0, 0.5] {
            let mut request = with("surface_gap_edge_roots", json!({"source_edge": edge}));
            request["gap_level_per_mm2"] = json!(level);
            expect_reply(request);
        }
    }
    // Contour graph, samples and polylines across the zero-gap support.
    for op in [
        "surface_gap_contour_graph",
        "surface_gap_contour_samples",
        "surface_gap_uv_polyline",
        "surface_gap_adaptive_polyline",
        "surface_gap_second_derivative",
        "surface_gap_second_order_polyline",
        "surface_gap_contour_slope",
    ] {
        expect_reply(with(
            op,
            json!({"uv_error": 1e-3, "max_vertices": 64, "return_field": false}),
        ));
    }
    // World-space lanes and plane sections.
    for op in [
        "surface_gap_world_polyline",
        "surface_gap_world_length",
        "surface_gap_world_distance",
        "surface_gap_world_bounds",
        "surface_gap_plane_section",
    ] {
        expect_reply(with(
            op,
            json!({
                "uv_error": 1e-3,
                "max_vertices": 64,
                "plane_normal": [0.0, 0.0, 1.0],
                "plane_offset_mm": 0.0,
                "probe_point": [0.5, 0.5, 0.0],
            }),
        ));
    }
    // Pair distance between two level contours of the same support.
    expect_reply(with(
        "surface_gap_pair_distance",
        json!({
            "target": to_value(&plane()).unwrap(),
            "target_transverse": [0.2, 0.5, 0.8],
            "target_knot_span": [0.0, 1.0],
            "target_direction": "u",
            "target_gap_level_per_mm2": 0.0,
            "target_max_depth": 6,
            "uv_error": 1e-3,
            "max_vertices": 64,
        }),
    ));
    // Unknown source edge and direction are typed errors.
    let reply = run(with(
        "surface_gap_edge_roots",
        json!({"source_edge": "diagonal"}),
    ));
    assert_eq!(reply["ok"].as_bool(), Some(false));
    let mut bad_direction = with("surface_gap_contour_graph", json!({}));
    bad_direction["direction"] = json!("w");
    assert_eq!(run(bad_direction)["ok"].as_bool(), Some(false));
}
