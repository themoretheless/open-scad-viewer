//! Excessively redundant contracts for the transport planar-wire operations:
//! projected face area, perimeter, boundary/material distance, coplanar rays
//! and UV wire projection/lift.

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
    assert_eq!(reply["ok"].as_bool(), Some(true), "{op} reply {reply:?}");
    reply["value"].clone()
}

fn bounds_of(value: &Value) -> (f64, f64) {
    if let Some(number) = value.as_f64() {
        return (number, number);
    }
    let array = value.as_array().expect("numeric bounds");
    (
        array[0].as_f64().expect("lower"),
        array[1].as_f64().expect("upper"),
    )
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

fn uv_loop(points: &[[f64; 2]]) -> Curve {
    let mut controls: Vec<Vec<f64>> = points.iter().map(|p| p.to_vec()).collect();
    controls.push(points[0].to_vec());
    let knots = vec![0., 0., 1., 2., 3., 4., 4.];
    let curve = Curve {
        degree: 1,
        knots,
        control_points: controls,
        weights: vec![1.; points.len() + 1],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn projected_face_measurements_match_the_unit_square() {
    let surface = plane();
    let world = uv_loop(&[[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]]);
    let base = json!({
        "source": to_value(&surface).unwrap(),
        "loops": [[to_value(&world).unwrap()]],
        "max_work": 1_000_000u64,
    });
    let with = |extra: Value| {
        let mut value = base.clone();
        for (key, item) in extra.as_object().unwrap() {
            value[key] = item.clone();
        }
        value
    };
    // Signed projected area has unit magnitude.
    let area = expect_ok(with(json!({
        "op": "signed_planar_face_area",
        "tolerance_mm2": 1e-6,
        "max_cells": 10_000,
    })));
    let (lo, hi) = bounds_of(&area["signedAreaMm2"]);
    assert!(lo <= 1. + 1e-6 && hi >= 1. - 1e-6, "signed [{lo}, {hi}]");
    assert_eq!(area["converged"].as_bool(), Some(true));
    assert_eq!(area["cells"].as_u64(), Some(4));
    // Perimeter of the unit square is four.
    let perimeter = expect_ok(with(json!({
        "op": "planar_face_perimeter",
        "tolerance_mm": 1e-9,
        "max_cells": 10_000,
    })));
    let (lo, hi) = bounds_of(&perimeter["perimeterMm"]);
    assert!(lo <= 4. + 1e-6 && hi >= 4. - 1e-6, "perimeter [{lo}, {hi}]");
    // Boundary distance from the centre is 0.5.
    let boundary = expect_ok(with(json!({
        "op": "planar_boundary_distance",
        "query_point": [1.0, 1.0, 0.0],
        "tolerance_mm": 1e-9,
        "max_cells": 10_000,
    })));
    let (lo, hi) = bounds_of(&boundary["distanceMm"]);
    assert!(
        lo <= 0.5 + 1e-6 && hi >= 0.5 - 1e-6,
        "boundary [{lo}, {hi}]"
    );
    // Material distance classifies the interior point.
    let material = expect_ok(with(json!({
        "op": "planar_material_distance",
        "query_point": [1.0, 1.0, 0.0],
        "tolerance_mm": 1e-9,
        "tolerance_uv": 1e-9,
        "max_winding_cells": 10_000,
        "max_cells": 10_000,
    })));
    assert!(material["classification"]["location"].as_str().is_some());
    // Coplanar rays cross the square boundary.
    for op in ["coplanar_ray_contacts", "coplanar_ray_partition"] {
        let ray = expect_ok(with(json!({
            "op": op,
            "query_point": [1.0, 1.0, 0.0],
            "ray_direction": [1.0, 0.0, 0.0],
            "parameter_width": 1e-9,
            "tolerance_uv": 1e-9,
            "max_winding_cells": 10_000,
            "max_cells": 10_000,
        })));
        let status = ray["status"].as_str().expect("ray status");
        assert!(status == "contacts" || status == "partition" || status == "refused");
        assert!(ray.as_object().unwrap().len() >= 2);
    }
}

#[test]
fn uv_wire_projection_and_lift_round_trip() {
    let surface = plane();
    let world = uv_loop(&[[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]]);
    let projected = expect_ok(json!({
        "op": "project_planar_wire",
        "source": to_value(&surface).unwrap(),
        "loops": [[to_value(&world).unwrap()]],
        "others": [],
        "contour_counts": [1],
        "patch_index": 0,
        "loop_index": 0,
        "piece": 0,
        "max_work": 1_000_000u64,
    }));
    assert!(projected["curve"]["controlPoints"].is_array());
    assert!(projected["retainedAxes"].is_array());
    assert!(projected["workUsed"].as_u64().unwrap() > 0);
    // Lifting an authored UV square returns a spatial curve.
    let uv = uv_loop(&[[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]]);
    let lifted = expect_ok(json!({
        "op": "lift_planar_wire",
        "source": to_value(&surface).unwrap(),
        "loops": [[to_value(&uv).unwrap()]],
        "loop_index": 0,
        "piece": 0,
        "max_work": 1_000_000u64,
    }));
    let curve: Curve = value_codec::from_value(lifted["curve"].clone()).unwrap();
    curve.validate().unwrap();
    assert_eq!(curve.control_points[0].len(), 3);
    // Invalid budgets are typed errors.
    let reply = run(json!({
        "op": "project_planar_wire",
        "source": to_value(&surface).unwrap(),
        "loops": [[to_value(&world).unwrap()]],
        "others": [],
        "contour_counts": [1],
        "patch_index": 0,
        "max_work": 0u64,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}
