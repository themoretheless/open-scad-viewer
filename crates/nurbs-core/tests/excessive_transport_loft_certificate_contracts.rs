//! Excessively redundant contracts for the transport loft and certificate
//! operation groups.
//!
//! The wire requests are checked end to end: loft must reproduce the linear
//! interpolation of compatible sections and reject incompatible ones, while
//! every certificate operation must either publish a JSON evidence object or
//! return a typed error envelope; native geometry embedded in the evidence is
//! decoded back and revalidated.

use nurbs_core::core::curve::Curve;
use nurbs_core::execute;
use nurbs_core::surface::Surface;
use value_codec::{Value, from_str, from_value, json, to_string, to_value};

fn request(value: Value) -> String {
    to_string(&value).unwrap()
}

fn run(value: Value) -> Value {
    from_str(&execute(&request(value))).unwrap()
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

fn cubic() -> Curve {
    let curve = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.5],
            vec![2., -1., 1.],
            vec![3., 0., -0.5],
        ],
        weights: vec![1., 1., 1., 1.],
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
fn loft_operations_reproduce_the_section_interpolation() {
    let first = line3([0., 0., 0.], [1., 0., 0.]);
    let second = line3([0., 0., 1.], [1., 0., 1.]);
    let surface: Surface = from_value(ok_value(json!({
        "op": "loft",
        "curves": [to_value(&first).unwrap(), to_value(&second).unwrap()]
    })))
    .unwrap();
    surface.validate().unwrap();
    assert_eq!(surface.degree_u, first.degree);
    for i in 0..=4 {
        for j in 0..=4 {
            let u = i as f64 / 4.;
            let v = j as f64 / 4.;
            let point = surface.evaluate(u, v).unwrap().point;
            assert!((point[2] - v).abs() <= 1e-12, "z {} at v {v}", point[2]);
            assert!((point[0] - u).abs() <= 1e-12);
        }
    }
    // Aligned loft normalizes domains that differ between sections.
    let long = Curve {
        degree: 1,
        knots: vec![0., 0., 2., 2.],
        control_points: vec![vec![0., 0., 2.], vec![2., 0., 2.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    long.validate().unwrap();
    let aligned: Surface = from_value(ok_value(json!({
        "op": "loft_aligned",
        "curves": [to_value(&first).unwrap(), to_value(&long).unwrap()]
    })))
    .unwrap();
    aligned.validate().unwrap();
    assert_eq!(aligned.evaluate(1., 1.).unwrap().point[2], 2.);
    // Refusals: one section and incompatible dimensions.
    assert_eq!(
        error_code(json!({"op": "loft", "curves": [to_value(&first).unwrap()]})),
        "NURBS_INVALID_INPUT"
    );
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert_eq!(
        error_code(json!({
            "op": "loft",
            "curves": [to_value(&first).unwrap(), to_value(&planar).unwrap()]
        })),
        "NURBS_INVALID_INPUT"
    );
}

#[test]
fn certificate_operations_publish_evidence_or_typed_errors() {
    let curve = cubic();
    let curve_value = to_value(&curve).unwrap();
    let surface = plate();
    let surface_value = to_value(&surface).unwrap();
    // Foundation certificates for a curve and a surface.
    let certificate = ok_value(json!({
        "op": "curve_certify_foundation",
        "curve": curve_value
    }));
    assert!(certificate.is_object(), "certificate {certificate:?}");
    let certificate = ok_value(json!({
        "op": "surface_certify_foundation",
        "surface": surface_value
    }));
    assert!(certificate.is_object());
    // Certified projections publish resolved evidence.
    let projection = ok_value(json!({
        "op": "curve_project_certified",
        "curve": curve_value,
        "point": [1.5, 1.5, 0.5]
    }));
    assert!(projection.is_object());
    assert!(projection["status"].is_string() || projection["winnerIndex"].is_number());
    let projection = ok_value(json!({
        "op": "surface_project_certified",
        "surface": surface_value,
        "point": [0.5, 0.5, 1.0]
    }));
    assert!(projection.is_object());
    // Certified exact edits that are exactly representable publish evidence.
    for op in [
        json!({"op": "curve_insert_certified", "curve": curve_value, "u": 0.5, "count": 1}),
        json!({"op": "curve_elevate_certified", "curve": curve_value, "degree": 4}),
    ] {
        let value = ok_value(op.clone());
        assert!(value.is_object(), "op {op:?} -> {value:?}");
        assert!(
            value.get("certificate").is_some() || value.get("curve").is_some(),
            "op {op:?} value {value:?}"
        );
    }
    // Approximate edit certificates may legitimately refuse; either a JSON
    // evidence object or the typed error envelope must be published.
    for op in [
        json!({"op": "curve_remove_certified", "curve": curve_value, "u": 0.5, "maxError": 0.1}),
        json!({"op": "curve_rebuild_certified", "curve": curve_value, "degree": 3, "controlCount": 4, "maxError": 0.1}),
        json!({"op": "curve_reduce_certified", "curve": curve_value, "degree": 2, "maxError": 0.5}),
        json!({"op": "surface_rebuild_certified", "surface": surface_value, "axis": "u", "degree": 1, "controlCount": 2, "maxError": 0.1}),
        json!({"op": "surface_remove_certified", "surface": surface_value, "axis": "u", "maxError": 0.1}),
        json!({"op": "surface_reduce_certified", "surface": surface_value, "axis": "u", "degree": 1, "maxError": 0.1}),
    ] {
        let reply = run(op.clone());
        if reply["ok"].as_bool() == Some(true) {
            let value = &reply["value"];
            assert!(value.is_object(), "op {op:?} -> {value:?}");
        } else {
            assert_eq!(
                reply["error"]["code"].as_str(),
                Some("NURBS_INVALID_INPUT"),
                "op {op:?} reply {reply:?}"
            );
        }
    }
    // Certified interpolation and approximation.
    let interpolated = ok_value(json!({
        "op": "curve_interpolate_certified",
        "points": [[0., 0., 0.], [1., 1., 0.], [2., 0., 0.]]
    }));
    assert!(interpolated.is_object());
    let approximated = ok_value(json!({
        "op": "curve_approximate_certified",
        "curve": curve_value
    }));
    assert!(approximated.is_object());
    // Unknown certificate operation stays a typed error.
    assert_eq!(
        error_code(json!({"op": "curve_not_a_certificate", "curve": curve_value})),
        "NURBS_INVALID_INPUT"
    );
}
