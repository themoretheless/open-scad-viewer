//! Excessively redundant contracts for transport airfoil, wing-loft,
//! intersection-measurement and surface-seam handlers.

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

#[test]
fn airfoil_section_requests_answer() {
    expect_reply(json!({
        "op": "naca_five_digit_profile",
        "profile_code": 2412u32,
        "chord_mm": 1.0,
        "closed": false,
        "samples": 64,
        "degree": 3,
        "control_count": 32,
    }));
    let profile = json!({
        "n1": 0.5,
        "n2": 1.0,
        "upper_coefficients": [0.2, 0.15, 0.1],
        "lower_coefficients": [-0.2, -0.15, -0.1],
    });
    expect_reply(json!({
        "op": "cst_spline_profile",
        "chord_mm": 1.0,
        "n1": profile["n1"],
        "n2": profile["n2"],
        "upper_coefficients": profile["upper_coefficients"],
        "lower_coefficients": profile["lower_coefficients"],
        "samples": 64,
        "degree": 3,
        "control_count": 32,
    }));
    expect_reply(json!({
        "op": "cst_section_integrals",
        "chord_mm": 1.0,
        "n1": profile["n1"],
        "n2": profile["n2"],
        "upper_coefficients": profile["upper_coefficients"],
        "lower_coefficients": profile["lower_coefficients"],
        "max_work": 1_000_000u64,
    }));
}

#[test]
fn intersection_measurements_answer() {
    let curve = line3([0.5, 0.5, -1.], [0.5, 0.5, 1.]);
    expect_reply(json!({
        "op": "curve_plane_roots",
        "curve": to_value(&curve).unwrap(),
        "plane_normal": [0.0, 0.0, 1.0],
        "plane_offset_mm": 0.0,
        "parameter_tolerance": 1e-6,
        "max_cells": 10_000,
    }));
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let target = line3([0., 1., 0.], [1., 1., 0.]);
    expect_reply(json!({
        "op": "curve_pair_crossings",
        "curve": to_value(&first).unwrap(),
        "target": to_value(&target).unwrap(),
        "tolerance_mm": 1e-6,
        "max_cells": 10_000,
    }));
    expect_reply(json!({
        "op": "surface_ray_hits",
        "surface": to_value(&plane(0.)).unwrap(),
        "ray_origin": [0.5, 0.5, 1.0],
        "ray_direction": [0.0, 0.0, -1.0],
        "parameter_tolerance": 1e-6,
        "max_cells": 10_000,
    }));
}

#[test]
fn surface_seam_and_wing_loft_requests_answer() {
    let first = plane(0.);
    let second = {
        let mut surface = plane(0.);
        for row in &mut surface.control_points {
            for point in row {
                point[2] = 0.;
            }
        }
        surface
    };
    for (op, extra) in [
        (
            "surface_seam_g0",
            json!({"tolerance_mm": 1e-6, "max_cells": 10_000}),
        ),
        (
            "surface_seam_g1",
            json!({"tolerance_mm": 1e-6, "normal_tolerance": 1e-6, "max_cells": 10_000}),
        ),
        (
            "surface_seam_g2",
            json!({
                "tolerance_mm": 1e-6,
                "normal_tolerance": 1e-6,
                "curvature_tolerance_per_mm": 1e-6,
                "segments": 8,
                "max_cells": 10_000
            }),
        ),
    ] {
        let mut request = json!({
            "op": op,
            "surface": to_value(&first).unwrap(),
            "target": to_value(&second).unwrap(),
            "source_edge": "u_max",
            "target_edge": "u_min",
            "reverse": false,
        });
        for (key, value) in extra.as_object().unwrap() {
            request[key] = value.clone();
        }
        expect_reply(request);
    }
    // A wing loft over two matching sections.
    let profile = line2([0., 0.], [1., 0.]);
    expect_reply(json!({
        "op": "wing_loft_surface",
        "profiles": [to_value(&profile).unwrap(), to_value(&profile).unwrap()],
        "wing_stations": [[0.0, 0.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 0.0, 1.0]],
        "wing_tip": "open",
        "fold_grid": 8,
    }));
}
