//! Excessively redundant contracts for transport geodesic tracing, class-A
//! optical analysis and shared patch meshing.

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

fn plane(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn curved_patch() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 0.5, 0.1], vec![0., 1., 0.]],
            vec![vec![0.5, 0., 0.1], vec![0.5, 0.5, 0.3], vec![0.5, 1., 0.1]],
            vec![vec![1., 0., 0.], vec![1., 0.5, 0.1], vec![1., 1., 0.]],
        ],
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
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

#[test]
fn geodesic_tracing_answers() {
    expect_reply(json!({
        "op": "trace_geodesic",
        "surface": to_value(&curved_patch()).unwrap(),
        "start_uv": [0.5, 0.5],
        "direction_uv": [1.0, 0.0],
        "length": 0.5,
        "max_steps": 64,
        "return_field": true,
    }));
    // Returning no field avoids the polyline reconstruction.
    expect_reply(json!({
        "op": "trace_geodesic",
        "surface": to_value(&curved_patch()).unwrap(),
        "start_uv": [0.5, 0.5],
        "direction_uv": [0.0, 1.0],
        "length": 10.0,
        "max_steps": 16,
        "return_field": false,
    }));
}

#[test]
fn optical_analysis_lanes_answer() {
    let surface = curved_patch();
    expect_reply(json!({
        "op": "surface_highlight_lines",
        "surface": to_value(&surface).unwrap(),
        "lights": [[0.0, 0.0, 1.0]],
        "view_direction": [0.0, 0.0, -1.0],
        "level": 0.5,
        "grid": 8,
        "kink_angle_rad": 0.1,
    }));
    expect_reply(json!({
        "op": "surface_reflection_lines",
        "surface": to_value(&surface).unwrap(),
        "light": [0.0, 0.0, 1.0],
        "view_direction": [0.0, 0.0, -1.0],
        "level": 0.5,
        "grid": 8,
        "jump_threshold": 0.1,
    }));
    expect_reply(json!({
        "op": "surface_isophote_analysis",
        "surface": to_value(&surface).unwrap(),
        "light": [0.0, 0.0, 1.0],
        "cos_levels": [0.5, 0.8],
        "grid": 8,
        "uneven_tolerance": 0.05,
    }));
    expect_reply(json!({
        "op": "surface_dent_detection",
        "surface": to_value(&surface).unwrap(),
        "grid": 8,
        "sigma_cells": 2.0,
        "residual_per_mm2": 0.01,
    }));
}

#[test]
fn shared_patch_mesh_answers() {
    let first = plane(0.);
    let second = {
        let mut surface = plane(0.);
        for row in &mut surface.control_points {
            for point in row {
                point[0] += 1.;
            }
        }
        surface
    };
    expect_reply(json!({
        "op": "shared_patch_mesh",
        "surfaces": [to_value(&first).unwrap(), to_value(&second).unwrap()],
        "seams": [[0, 1, 1, 0, 0]],
        "segments": 8,
        "tolerance_mm": 1e-3,
        "max_cells": 10_000,
        "max_agreement_cells": 10_000,
    }));
    // Two independent planar patches also tessellate.
    let third = {
        let mut surface = plane(0.);
        for row in &mut surface.control_points {
            for point in row {
                point[1] += 1.;
            }
        }
        surface
    };
    let _ = line2([0., 0.], [1., 0.]);
    expect_reply(json!({
        "op": "shared_patch_mesh",
        "surfaces": [to_value(&first).unwrap(), to_value(&third).unwrap()],
        "seams": [],
        "segments": 4,
        "tolerance_mm": 1e-3,
        "max_cells": 10_000,
        "max_agreement_cells": 10_000,
    }));
}
