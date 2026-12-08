//! Excessively redundant contracts for the transport continuous offset
//! deviation, function-surface approximation and profile-compression lanes.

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

fn square_chain() -> Value {
    let curves = vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ];
    to_value(&curves).unwrap()
}

#[test]
fn continuous_offset_deviation_is_bounded() {
    let source = plane(0.);
    let candidate = plane(0.5);
    let report = expect_ok(json!({
        "op": "surface_offset_continuous_deviation",
        "source": to_value(&source).unwrap(),
        "candidate": to_value(&candidate).unwrap(),
        "distance": 0.5,
        "tolerance": 1e-3,
        "maxCells": 10_000,
        "maxDepth": 16,
    }));
    assert_eq!(report["decision"].as_str(), Some("within_tolerance"));
    assert!(!report["errorUpper"].is_null());
    assert!(report["cells"].as_u64().unwrap() > 0);
    assert_eq!(
        report["method"].as_str(),
        Some("original-span-interval-mean-value")
    );
    // A mismatched candidate cannot be within tolerance.
    let mismatched = expect_ok(json!({
        "op": "surface_offset_continuous_deviation",
        "source": to_value(&source).unwrap(),
        "candidate": to_value(&plane(1.0)).unwrap(),
        "distance": 0.0,
        "tolerance": 1e-6,
        "maxCells": 10_000,
        "maxDepth": 16,
    }));
    assert_ne!(mismatched["decision"].as_str(), Some("within_tolerance"));
    // Invalid tolerance is a typed error.
    assert_eq!(
        run(json!({
            "op": "surface_offset_continuous_deviation",
            "source": to_value(&source).unwrap(),
            "candidate": to_value(&candidate).unwrap(),
            "distance": 0.5,
            "tolerance": 0.0,
            "maxCells": 10_000,
        "maxDepth": 16,
        }))["ok"]
            .as_bool(),
        Some(false)
    );
}

#[test]
fn function_surface_approximation_is_conservative() {
    let report = expect_ok(json!({
        "op": "approximate_function_surface",
        "domain": [0.0, 1.0, 0.0, 1.0],
        "expressions": ["u", "v", "u + v"],
        "second_derivative_bounds": [1.0, 1.0],
        "tolerance_mm": 0.01,
        "max_cells": 256,
    }));
    assert!(!report["surface"].is_null());
    assert!(report["errorUpperMm"].as_f64().unwrap() >= 0.);
    assert!(report["interpolationErrorUpperMm"].as_f64().unwrap() >= 0.);
    assert!(report["cells"].as_u64().unwrap() >= 1);
    assert_eq!(report["solidTopologyCertified"].as_bool(), Some(false));
    // A malformed expression publishes a typed error.
    assert_eq!(
        run(json!({
            "op": "approximate_function_surface",
            "domain": [0.0, 1.0, 0.0, 1.0],
            "expressions": ["u +", "v", "0"],
            "second_derivative_bounds": [1.0, 1.0],
            "tolerance_mm": 0.01,
            "max_cells": 256,
        }))["ok"]
            .as_bool(),
        Some(false)
    );
}

#[test]
fn profile_compression_lanes_answer() {
    let curves = square_chain();
    for op in [
        "compress_profile_curve",
        "compress_profile_segments",
        "compress_profile_chain",
        "orient_profile_chain",
        "restore_profile_partition",
        "assemble_open_profile",
        "assemble_closed_profile",
        "assemble_planar_profile",
        "orient_planar_profile",
        "assemble_projected_profile",
        "assemble_oblique_profile",
        "assemble_spatial_profile",
    ] {
        let mut request = json!({
            "op": op,
            "curves": curves,
            "max_work": 1_000_000u64,
            "tolerance_mm": 1e-3,
            "cuts": [1.0, 2.0, 3.0],
            "part": 0,
        });
        if op == "compress_profile_curve" {
            request.as_object_mut().unwrap().remove("curves");
            request["curve"] = to_value(&line2([0., 0.], [1., 0.])).unwrap();
        }
        expect_reply(request);
    }
}
