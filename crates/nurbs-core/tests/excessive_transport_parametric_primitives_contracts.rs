//! Excessively redundant contracts for the transport parametric primitives:
//! ribbons, pipes, catenoids, screw surfaces, clothoids, spirals, helicoids
//! and superellipsoid patches.

use nurbs_core::core::curve::Curve;
use nurbs_core::execute;
use value_codec::{Value, from_str, json, to_string, to_value};

fn run(value: Value) -> Value {
    from_str(&execute(&to_string(&value).unwrap())).unwrap()
}

fn expect_ok(value: Value) -> Value {
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(true), "reply {reply:?}");
    reply["value"].clone()
}

fn expect_error(value: Value) {
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(false), "reply {reply:?}");
    assert!(reply["error"]["code"].as_str().is_some());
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

#[test]
fn sweep_style_primitives_publish_geometry() {
    let path = line3([0., 0., 0.], [2., 0., 0.]);
    let width = line3([0., 0., 0.], [0., 0., 1.]);
    // Width and radius laws must be positive [value, 0, 0] controls.
    let width_law = line3([1., 0., 0.], [2., 0., 0.]);
    let radius_law = line3([0.25, 0., 0.], [0.5, 0., 0.]);
    let normal = [0.0, 0.0, 1.0];
    // Ribbon, constant and variable pipes.
    for op in ["surface_ribbon", "surface_variable_pipe", "surface_pipe"] {
        let request = match op {
            "surface_ribbon" => json!({
                "op": op,
                "path": to_value(&path).unwrap(),
                "width": to_value(&width_law).unwrap(),
                "normal": normal,
                "sections": 8,
                "max_deviation": 0.01,
            }),
            "surface_variable_pipe" => json!({
                "op": op,
                "path": to_value(&path).unwrap(),
                "radius": to_value(&radius_law).unwrap(),
                "normal": normal,
                "sections": 8,
                "max_deviation": 0.01,
            }),
            _ => json!({
                "op": op,
                "path": to_value(&path).unwrap(),
                "radius": 0.25,
                "normal": normal,
                "sections": 8,
                "max_deviation": 0.01,
            }),
        };
        let payload = expect_ok(request);
        assert!(!payload.is_null());
    }
    // Catenoid, screw, helicoid patches and helicoid surface.
    let profile = line3([1., 0., 0.], [1., 0., 1.]);
    for request in [
        json!({"op": "surface_catenoid_patches", "center": [0.0,0.0,0.0], "scale": 1.0, "start_z": 0.0, "end_z": 1.0, "max_deviation": 0.01}),
        json!({"op": "surface_screw", "profile": to_value(&profile).unwrap(), "origin": [0.0,0.0,0.0], "axis": [0.0,0.0,1.0], "height": 1.0, "turns": 1.0, "phase_degrees": 0.0, "max_deviation": 0.01}),
        json!({"op": "surface_helicoid_patches", "center": [0.0,0.0,0.0], "inner_radius": 0.2, "outer_radius": 1.0, "height": 1.0, "turns": 1.0, "phase_degrees": 0.0, "max_deviation": 0.01}),
        json!({"op": "surface_helicoid", "center": [0.0,0.0,0.0], "inner_radius": 0.2, "outer_radius": 1.0, "height": 1.0, "turns": 1.0, "phase_degrees": 0.0, "max_deviation": 0.01}),
        json!({"op": "surface_extrude_patches", "curve": to_value(&width).unwrap(), "vector": [1.0,0.0,0.0]}),
    ] {
        let payload = expect_ok(request);
        assert!(!payload.is_null());
    }
}

#[test]
fn analytic_curve_primitives_publish_geometry() {
    for request in [
        json!({"op": "curve_clothoid", "center": [0.0,0.0,0.0], "length": 2.0, "start_curvature": 0.0, "end_curvature": 1.0, "phase_degrees": 0.0, "max_deviation": 0.01}),
        json!({"op": "curve_spherical_spiral", "center": [0.0,0.0,0.0], "radius": 1.0, "longitude_turns": 1.0, "latitude_turns": 0.25, "longitude_phase_degrees": 0.0, "latitude_phase_degrees": 0.0, "max_deviation": 0.01}),
        json!({"op": "curve_toroidal_spiral", "center": [0.0,0.0,0.0], "major_radius": 1.0, "minor_radius": 0.25, "major_turns": 1.0, "minor_turns": 2.0, "major_phase_degrees": 0.0, "minor_phase_degrees": 0.0, "max_deviation": 0.01}),
        json!({"op": "curve_torus_knot", "center": [0.0,0.0,0.0], "major_radius": 1.0, "minor_radius": 0.25, "p": 2, "q": 3, "major_phase_degrees": 0.0, "minor_phase_degrees": 0.0, "max_deviation": 0.01}),
    ] {
        let payload = expect_ok(request);
        assert!(!payload.is_null());
    }
    // Superellipsoid patches publish encoded surfaces plus a report.
    let payload = expect_ok(json!({
        "op": "superellipsoid_patches",
        "center": [0.0,0.0,0.0],
        "radii": [1.0,1.0,1.0],
        "exponents": [2.0,2.0],
        "tolerance": 0.05,
        "max_cells": 256,
    }));
    assert!(payload["patches"].is_array());
    assert!(payload["report"].is_object());
    // Invalid requests are typed errors.
    expect_error(
        json!({"op": "surface_pipe", "path": to_value(&line3([0.,0.,0.],[1.,0.,0.])).unwrap(), "radius": -1.0, "normal": [0.0,0.0,1.0], "sections": 8, "max_deviation": 0.01}),
    );
    expect_error(
        json!({"op": "curve_clothoid", "center": [0.0,0.0,0.0], "length": 0.0, "start_curvature": 0.0, "end_curvature": 0.0, "phase_degrees": 0.0, "max_deviation": 0.01}),
    );
    expect_error(
        json!({"op": "superellipsoid_patches", "center": [0.0,0.0,0.0], "radii": [0.0,1.0,1.0], "exponents": [2.0,2.0], "tolerance": 0.05, "max_cells": 256}),
    );
}
