//! Excessively redundant contracts for transport qualified surface
//! intersection, pcurve seam/agreement requests and world-face mass handlers.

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

fn graph(slope: f64) -> nurbs_core::surface::Surface {
    let x = [-1., 0., 1.];
    let control_points = (0..3)
        .map(|i| (0..3).map(|j| vec![x[i], x[j], slope * x[i]]).collect())
        .collect();
    let surface = nurbs_core::surface::Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn plane(z: f64) -> nurbs_core::surface::Surface {
    let surface = nurbs_core::surface::Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![-1., -1., z], vec![-1., 1., z]],
            vec![vec![1., -1., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn line2(a: [f64; 2], b: [f64; 2]) -> nurbs_core::curve::Curve {
    let curve = nurbs_core::curve::Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn square_loop() -> Vec<nurbs_core::curve::Curve> {
    vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]
}

#[test]
fn qualified_surface_intersection_handler_answers() {
    // Transverse affine graphs produce a closed/degenerate qualified branch.
    expect_reply(json!({
        "op": "inspect_surface_intersection",
        "surface": to_value(&graph(0.)).unwrap(),
        "target": to_value(&graph(1.)).unwrap(),
    }));
    // A coincident pair stays typed.
    expect_reply(json!({
        "op": "inspect_surface_intersection",
        "surface": to_value(&plane(0.)).unwrap(),
        "target": to_value(&plane(0.)).unwrap(),
    }));
}

#[test]
fn seam_requests_answer() {
    let trace = line2([0.2, 0.5], [0.8, 0.5]);
    expect_reply(json!({
        "op": "classify_uv_seam",
        "curve": to_value(&trace).unwrap(),
        "axis": "u",
        "seam": 0.5,
        "max_work": 1_000_000u64,
    }));
    expect_reply(json!({
        "op": "split_uv_seam",
        "curve": to_value(&trace).unwrap(),
        "axis": "u",
        "seam": 0.5,
        "max_work": 1_000_000u64,
    }));
    // Agreement lanes between two identical traces.
    for op in [
        "check_seam_gap",
        "check_seam_angle",
        "compare_seam_orientations",
        "compare_uv_traces",
        "compare_uv_tangents",
        "verify_uv_edge",
    ] {
        expect_reply(json!({
            "op": op,
            "surface": to_value(&plane(0.)).unwrap(),
            "target": to_value(&plane(0.)).unwrap(),
            "curve": to_value(&trace).unwrap(),
            "target_curve": to_value(&trace).unwrap(),
            "max_work": 1_000_000u64,
        }));
    }
}

#[test]
fn world_face_mass_handlers_answer() {
    let surface = plane(0.);
    let loops = json!([to_value(&square_loop()).unwrap()]);
    for op in [
        "bound_world_face_mass",
        "bound_principal_face_moments",
        "bound_principal_face_directions",
        "world_face_mass",
        "principal_face_moments",
        "principal_face_directions",
    ] {
        let mut request = json!({
            "op": op,
            "source": to_value(&surface).unwrap(),
            "loops": loops,
            "max_work": 1_000_000u64,
            "max_cells": 10_000,
            "chart_origin": [0.0, 0.0],
            "moment_tolerances": [1e-6, 1e-6, 1e-6],
        });
        request["max_work"] = json!(1_000_000u64);
        expect_reply(request);
    }
}
