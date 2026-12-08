//! Excessively redundant contracts for assorted transport request handlers:
//! UV loop queries, terminal-span edits, curvature reconstruction, biarc
//! fitting, curve pullback, cloud fitting and plane-side audits.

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

fn expect_ok(value: Value) -> Value {
    let op = value["op"].as_str().unwrap_or("?").to_string();
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(true), "{op}: {reply:?}");
    reply["value"].clone()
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

fn uv_square_pieces() -> Vec<Curve> {
    vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]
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
fn uv_loops_and_terminal_span_edits() {
    let pieces = uv_square_pieces();
    let loops = json!([to_value(&pieces).unwrap()]);
    let closure = expect_ok(json!({"op": "uv_loop_closure", "loops": loops}));
    assert_eq!(closure["exactJoins"].as_bool(), Some(true));
    let simplicity = expect_ok(json!({
        "op": "uv_loop_simplicity",
        "loops": loops,
        "tolerance_uv": 1e-6,
        "max_pairs": 100,
        "max_cells": 10_000,
    }));
    assert!(simplicity["provenSimple"].as_bool().is_some());
    let location = expect_ok(json!({
        "op": "uv_trim_location",
        "loops": loops,
        "tolerance_uv": 1e-6,
        "u": 0.5,
        "v": 0.5,
        "max_cells": 10_000,
    }));
    assert!(!location["location"].is_null());
    // Terminal span edits: linear simplification and G1 extension.
    let chain = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 3.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 0., 0.],
            vec![2., 0., 0.],
            vec![3., 0., 0.],
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    };
    chain.validate().unwrap();
    let simplified = expect_ok(json!({
        "op": "simplify_linear_curve",
        "curve": to_value(&chain).unwrap(),
        "max_work": 1_000_000u64,
    }));
    assert!(simplified.is_object());
    assert!(simplified.get("retainedControls").is_some());
    let extended = expect_ok(json!({
        "op": "extend_terminal_curve",
        "curve": to_value(&line3([0., 0., 0.], [1., 0., 0.])).unwrap(),
        "distance_mm": 0.5,
        "continuity_class": "G1",
        "source_end": "end",
    }));
    assert!(!extended["curve"].is_null());
    let extended_surface = expect_reply(json!({
        "op": "extend_surface_boundary",
        "surface": to_value(&plane()).unwrap(),
        "distance_mm": 0.5,
        "continuity_class": "G1",
        "source_edge": "u_min",
    }));
    assert!(!extended_surface.is_null());
}

#[test]
fn reconstruction_fit_and_pullback_requests() {
    // Straight-line reconstruction from zero curvature samples.
    let reconstruction = expect_ok(json!({
        "op": "curve_from_curvature_samples",
        "stations_mm": [0.0, 0.5, 1.0],
        "curvatures_per_mm": [0.0, 0.0, 0.0],
        "origin": [0.0, 0.0],
        "start_angle_rad": 0.0,
        "tolerance_mm": 1e-6,
    }));
    assert!(!reconstruction["curve"].is_null());
    assert!(reconstruction["fitConverged"].as_bool().is_some());
    // Biarc fitting of a curved cubic.
    let curved = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 1., 0.],
            vec![2., -1., 0.],
            vec![3., 0., 0.],
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    };
    curved.validate().unwrap();
    let biarc = expect_reply(json!({
        "op": "fit_biarc_piece",
        "curve": to_value(&curved).unwrap(),
        "tolerance_mm": 0.01,
        "max_arcs": 8,
        "piece": 0,
    }));
    assert!(!biarc.is_null());
    // Exact UV pullback of a curve lying on the plane.
    let on_plane = line3([0.2, 0.5, 0.], [0.8, 0.5, 0.]);
    let pullback = expect_reply(json!({
        "op": "pullback_curve_to_uv",
        "curve": to_value(&on_plane).unwrap(),
        "surface": to_value(&plane()).unwrap(),
        "tolerance_mm": 1e-6,
        "max_segments": 32,
        "max_iterations": 32,
        "agreement_cells": 1_000,
    }));
    assert!(!pullback.is_null());
}

#[test]
fn cloud_fits_and_plane_side_audits() {
    // Points sampled on the unit sphere.
    let mut sphere_points = Vec::new();
    for phi in [0.3f64, 1.0, 1.7] {
        for theta in [0.0f64, 1.0, 2.0, 3.0] {
            sphere_points.push(json!([
                phi.sin() * theta.cos(),
                phi.sin() * theta.sin(),
                phi.cos()
            ]));
        }
    }
    let sphere = expect_reply(json!({"op": "fit_sphere_cloud", "points": sphere_points}));
    assert!(!sphere.is_null());
    // Points on a plane patch.
    let plane_points = json!([
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 0.0],
    ]);
    let fitted_plane = expect_reply(json!({
        "op": "fit_plane_cloud",
        "points": plane_points,
        "width": 1.0,
        "height": 1.0,
    }));
    assert!(!fitted_plane.is_null());
    // Plane-side audit and refinement on the periodic ring surface.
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
    let audited = expect_reply(json!({
        "op": "audit_plane_side",
        "surface": to_value(&surface).unwrap(),
        "plane_normal": [0.0, 0.0, 1.0],
        "plane_offset_mm": 0.5,
        "max_work": 100_000u64,
    }));
    assert!(!audited.is_null());
    expect_reply(json!({
        "op": "refine_plane_side",
        "surface": to_value(&surface).unwrap(),
        "plane_normal": [0.0, 0.0, 1.0],
        "plane_offset_mm": 0.5,
        "max_depth": 4,
        "max_work": 100_000u64,
    }));
    // Invalid cloud data is a typed error.
    let reply = run(json!({"op": "fit_sphere_cloud", "points": [[0.0, 0.0, 0.0]]}));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}
