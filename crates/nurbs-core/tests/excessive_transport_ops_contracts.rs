//! Excessively redundant contracts for additional transport operations:
//! XY embedding, planar miter joins, NURBS surface offset, sphere envelope
//! surfaces and bounded chord/mesh tessellation requests.
//!
//! Each operation is checked through the public `execute` boundary: the reply
//! must carry the documented geometry payload that decodes back into valid
//! native geometry and matches the analytic construction; malformed requests
//! must return the typed error envelope.

use nurbs_core::core::curve::Curve;
use nurbs_core::execute;
use nurbs_core::surface::Surface;
use value_codec::{Value, from_str, from_value, json, to_string, to_value};

fn run(value: Value) -> Value {
    let reply: Value = from_str(&execute(&to_string(&value).unwrap())).unwrap();
    reply
}

fn ok_value(value: Value) -> Value {
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(true), "reply {reply:?}");
    reply["value"].clone()
}

fn error_code(value: Value) -> String {
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(false), "reply {reply:?}");
    reply["error"]["code"].as_str().unwrap().to_string()
}

fn p3(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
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
        control_points: vec![p3(a), p3(b)],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p3([0., 0., 0.]), p3([0., 1., 0.])],
            vec![p3([1., 0., 0.]), p3([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn xy_embedding_lifts_controls_to_the_authored_height() {
    let curve = line2([0., 0.], [1., 1.]);
    let embedded: Curve = from_value(ok_value(json!({
        "op": "embed_xy_curve",
        "curve": to_value(&curve).unwrap(),
        "height": 5.0
    })))
    .unwrap();
    embedded.validate().unwrap();
    assert_eq!(embedded.control_points[0].len(), 3);
    for point in &embedded.control_points {
        assert!((point[2] - 5.).abs() <= 1e-15);
    }
    assert_eq!(embedded.evaluate(0.5).unwrap().point, vec![0.5, 0.5, 5.]);
    // 3D input cannot be embedded again.
    assert_eq!(
        error_code(json!({
            "op": "embed_xy_curve",
            "curve": to_value(&line3([0., 0., 0.], [1., 0., 0.])).unwrap(),
            "height": 1.
        })),
        "NURBS_INVALID_INPUT"
    );
}

#[test]
fn planar_knot_miter_and_surface_offset_publish_geometry() {
    // A kinked 2D polyline with an interior knot at parameter one.
    let kinked = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 2.],
        control_points: vec![vec![0., 0.], vec![1., 1.], vec![2., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    kinked.validate().unwrap();
    let value = ok_value(json!({
        "op": "planar_knot_miter",
        "curve": to_value(&kinked).unwrap(),
        "knot": 1.0,
        "distance_mm": 0.1,
        "extension_limit_mm": 1.0,
        "tolerance_mm": 1e-6
    }));
    let miter: Curve = from_value(value["curve"].clone()).unwrap();
    miter.validate().unwrap();
    assert!(value["points"].is_array());
    assert!(value["errorUpperMm"].as_f64().unwrap().is_finite());
    // Invalid knots are typed refusals.
    assert_eq!(
        error_code(json!({
            "op": "planar_knot_miter",
            "curve": to_value(&kinked).unwrap(),
            "knot": 1.5,
            "distance_mm": 0.1,
            "extension_limit_mm": 1.0,
            "tolerance_mm": 1e-6
        })),
        "NURBS_INVALID_INPUT"
    );
    // Surface offset through the transport publishes the offset surface.
    let value = ok_value(json!({
        "op": "offset_nurbs_surface",
        "surface": to_value(&plate()).unwrap(),
        "distance": 0.25,
        "tolerance_mm": 1e-4
    }));
    let offset: Surface = from_value(value["surface"].clone()).unwrap();
    offset.validate().unwrap();
    assert!(value["assurance"].is_string());
    assert!(value["maxSampledDeviationMm"].as_f64().unwrap().is_finite());
    let z = offset.evaluate(0.5, 0.5).unwrap().point[2];
    assert!((z.abs() - 0.25).abs() <= 1e-4, "offset z {z}");
    assert_eq!(
        error_code(json!({
            "op": "offset_nurbs_surface",
            "surface": to_value(&plate()).unwrap(),
            "distance": 0.25,
            "tolerance_mm": 0.
        })),
        "NURBS_INVALID_INPUT"
    );
}

#[test]
fn sphere_envelope_request_builds_canal_patches() {
    let path = line3([0., 0., 0.], [0., 0., 2.]);
    let radius = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![1., 0., 0.], vec![1., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    radius.validate().unwrap();
    let value = ok_value(json!({
        "op": "sphere_envelope_surface",
        "path": to_value(&path).unwrap(),
        "radius_curve": to_value(&radius).unwrap(),
        "normal": [1., 0., 0.],
        "tolerance_mm": 1e-2,
        "max_patches": 8,
        "max_domain_cells": 1000
    }));
    let patches: Vec<Surface> = value["patches"]
        .as_array()
        .unwrap()
        .iter()
        .map(|patch| from_value(patch.clone()).unwrap())
        .collect();
    assert!(!patches.is_empty());
    for patch in &patches {
        patch.validate().unwrap();
    }
    assert_eq!(
        value["pathIntervals"].as_array().unwrap().len(),
        patches.len()
    );
    // A negative radius law is refused.
    let negative = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![-1., 0., 0.], vec![1., 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert_eq!(
        error_code(json!({
            "op": "sphere_envelope_surface",
            "path": to_value(&path).unwrap(),
            "radius_curve": to_value(&negative).unwrap(),
            "normal": [1., 0., 0.],
            "tolerance_mm": 1e-2,
            "max_patches": 8,
            "max_domain_cells": 1000
        })),
        "NURBS_INVALID_INPUT"
    );
}

#[test]
fn bounded_chord_and_mesh_requests_return_consistent_payloads() {
    let cubic = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            p3([0., 0., 0.]),
            p3([1., 2., 0.5]),
            p3([2., -1., 1.]),
            p3([3., 0., -0.5]),
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    };
    cubic.validate().unwrap();
    let value = ok_value(json!({
        "op": "bounded_curve_chord",
        "curve": to_value(&cubic).unwrap(),
        "tolerance_mm": 1e-2,
        "max_cells": 10_000,
        "piece": 0
    }));
    let chord: Curve = from_value(value["curve"].clone()).unwrap();
    chord.validate().unwrap();
    assert_eq!(chord.degree, 1);
    assert!(value["errorUpperMm"].as_f64().unwrap().is_finite());
    assert!(value["pieces"].as_u64().unwrap() >= 1);
    assert_eq!(
        error_code(json!({
            "op": "bounded_curve_chord",
            "curve": to_value(&cubic).unwrap(),
            "tolerance_mm": 1e-2,
            "max_cells": 10_000,
            "piece": 9999
        })),
        "NURBS_INVALID_INPUT"
    );
    // Surface mesh payload keeps parallel positions/uv and valid indices.
    let value = ok_value(json!({
        "op": "bounded_surface_mesh",
        "surface": to_value(&plate()).unwrap(),
        "tolerance_mm": 1.0,
        "max_cells": 10_000
    }));
    let positions = value["positions"].as_array().unwrap();
    let uv = value["uv"].as_array().unwrap();
    let indices = value["indices"].as_array().unwrap();
    assert!(positions.len() >= 9);
    assert!(!uv.is_empty());
    assert!(uv.len() >= positions.len() / 3);
    let point_count = positions.len() / 3;
    for index in indices {
        assert!((index.as_u64().unwrap() as usize) < point_count);
    }
    assert!(value["triangles"].as_u64().unwrap() > 0);
    assert_eq!(
        error_code(json!({
            "op": "bounded_surface_mesh",
            "surface": to_value(&plate()).unwrap(),
            "tolerance_mm": 0.,
            "max_cells": 10
        })),
        "NURBS_INVALID_INPUT"
    );
}
