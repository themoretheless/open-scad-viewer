//! Excessively redundant contracts for transport cloud diagnostics,
//! coordinate analysis and fillet surface handlers.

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

fn grid_points() -> Vec<[f64; 3]> {
    let mut points = Vec::new();
    for i in 0..5 {
        for j in 0..5 {
            points.push([i as f64 * 0.25, j as f64 * 0.25, 0.]);
        }
    }
    points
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
fn cloud_diagnostics_answer() {
    let points = to_value(&grid_points()).unwrap();
    let normals = to_value(&vec![[0., 0., 1.]; 25]).unwrap();
    expect_reply(json!({
        "op": "detect_cloud_primitives",
        "points": points,
        "normals": normals,
        "primitive_kind": "plane",
        "tolerance_mm": 1e-3,
        "min_inliers": 3,
        "max_iterations": 50,
        "max_primitives": 4,
    }));
    expect_reply(json!({
        "op": "orient_cloud_normals",
        "points": to_value(&grid_points()).unwrap(),
        "normals": normals,
    }));
    expect_reply(json!({
        "op": "segment_point_cloud",
        "points": to_value(&grid_points()).unwrap(),
        "normals": to_value(&vec![[0., 0., 1.]; 25]).unwrap(),
        "normal_angle_deg": 15.0,
        "curvature_threshold": 0.1,
        "min_region_size": 3,
        "neighbor_count": 8,
    }));
}

#[test]
fn coordinate_analysis_answers() {
    let curve = line3([0., 0., 0.], [1., 1., 0.]);
    let surface = plane(0.);
    expect_reply(json!({
        "op": "affine_control_support",
        "curve": to_value(&curve).unwrap(),
        "max_work": 1_000_000u64,
    }));
    expect_reply(json!({
        "op": "geometry_bounds_union",
        "items": [
            {"curve": to_value(&curve).unwrap()},
            {"surface": to_value(&surface).unwrap()}
        ],
    }));
    expect_reply(json!({
        "op": "geometry_conditioning",
        "curve": to_value(&curve).unwrap(),
    }));
    expect_reply(json!({
        "op": "coordinate_frame_local",
        "curve": to_value(&curve).unwrap(),
        "origin": [0.0, 0.0, 0.0],
        "frame_scale": 2.0,
    }));
    // Surface trace agreement between a lifted edge and its pcurve.
    let pcurve = line2([0., 0.], [1., 1.]);
    let lifted = line3([0., 0., 0.], [1., 1., 0.]);
    expect_reply(json!({
        "op": "surface_trace_agreement",
        "curve": to_value(&lifted).unwrap(),
        "pcurve": to_value(&pcurve).unwrap(),
        "surface": to_value(&surface).unwrap(),
        "reverse": false,
        "tolerance_mm": 1e-6,
        "max_cells": 10_000,
    }));
}

#[test]
fn fillet_surface_requests_answer() {
    let lower = plane(0.);
    let wall = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0.5, 0., 0.], vec![0.5, 1., 0.]],
            vec![vec![0.5, 0., 1.], vec![0.5, 1., 1.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    wall.validate().unwrap();
    expect_reply(json!({
        "op": "rolling_ball_fillet_surface",
        "surface": to_value(&lower).unwrap(),
        "target": to_value(&wall).unwrap(),
        "side_a": 0,
        "side_b": 1,
        "tolerance_mm": 1e-3,
        "max_march_steps": 32,
        "max_sections": 32,
        "radius": 0.2,
    }));
    expect_reply(json!({
        "op": "variable_radius_fillet_surface",
        "surface": to_value(&lower).unwrap(),
        "target": to_value(&wall).unwrap(),
        "side_a": 0,
        "side_b": 1,
        "tolerance_mm": 1e-3,
        "max_march_steps": 32,
        "max_sections": 32,
        "radius_stations": [[0.0, 0.1], [1.0, 0.2]],
    }));
}
