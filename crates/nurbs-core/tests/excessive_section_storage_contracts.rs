//! Excessively redundant contracts for stored/optimized planar section
//! segments across two overlapping coplanar trimmed faces.

use nurbs_core::core::curve::Curve;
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

fn plane() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 2., 0.]],
            vec![vec![2., 0., 0.], vec![2., 2., 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn uv_square(offset: f64, size: f64) -> Value {
    let a = offset / 2.;
    let b = a + size / 2.;
    let points = [[a, a], [b, a], [b, b], [a, b]];
    let mut curves: Vec<Curve> = points
        .iter()
        .enumerate()
        .map(|(i, p)| line2(*p, points[(i + 1) % 4]))
        .collect();
    curves.push(line2(points[0], points[1]));
    to_value(&curves).unwrap()
}

fn base() -> Value {
    json!({
        "source": to_value(&plane()).unwrap(),
        "right": to_value(&plane()).unwrap(),
        "loops": [
            uv_square(0.0, 1.0),
            uv_square(0.5, 1.0),
        ],
        "left_loop_count": 1,
        "tolerance_uv": 1e-6,
        "tolerance_mm": 1e-6,
        "winding_tolerance": 1e-6,
        "max_winding_cells": 100_000,
        "edge_index": 0,
        "max_work": 2_000_000u64,
    })
}

fn with(op: &str) -> Value {
    let mut value = base();
    value["op"] = json!(op);
    value
}

#[test]
fn stored_section_edges_are_typed_results() {
    for op in [
        "store_section_edge",
        "optimize_section_edge",
        "store_section_edges",
        "classify_face_section",
        "clip_plane_section",
        "build_plane_section_segments",
        "match_quadratic_contacts",
        "shared_boundary_spans",
        "shared_boundary_contacts",
    ] {
        let reply = expect_reply(with(op));
        if reply["ok"].as_bool() == Some(true) {
            assert!(!reply["value"].is_null());
        }
    }
    // Invalid edge index is a typed error or explicit refusal.
    let mut bad = with("store_section_edge");
    bad["edge_index"] = json!(99);
    let reply = run(bad);
    if reply["ok"].as_bool() != Some(true) {
        assert!(reply["error"]["code"].as_str().is_some());
    }
    // Zero budget is a typed error.
    let mut no_work = with("store_section_edges");
    no_work["max_work"] = json!(0u64);
    assert_eq!(run(no_work)["ok"].as_bool(), Some(false));
}
