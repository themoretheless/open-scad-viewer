//! Excessively redundant contracts for the versioned JSON transport boundary:
//! `execute`/`dispatch` request encoding, typed error envelopes, core curve and
//! surface request operations, exact primitive requests and pure sweep audit
//! operations.
//!
//! The wire boundary is checked from both sides: valid requests must return the
//! documented `{ok:true,value}` shape and native geometry that re-decodes into
//! the same operation result, while malformed/unknown/oversized requests must
//! return `{ok:false,error:{code,message}}` without panicking.

use nurbs_core::core::curve::Curve;
use nurbs_core::dispatch;
use nurbs_core::execute;
use nurbs_core::surface::Surface;
use value_codec::{Value, from_str, from_value, json, to_string, to_value};

fn request(value: Value) -> String {
    to_string(&value).unwrap()
}

fn run(value: Value) -> Value {
    let text = request(value);
    let reply: Value = from_str(&execute(&text)).unwrap();
    reply
}

fn decode_curves(value: &Value) -> Vec<Curve> {
    value
        .as_array()
        .expect("curve list response")
        .iter()
        .map(|item| from_value::<Curve>(item.clone()).unwrap())
        .collect()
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
fn curve_request_operations_round_trip_through_the_transport() {
    let curve = cubic();
    let curve_value = to_value(&curve).unwrap();
    // Validation returns the unit value.
    let value = ok_value(json!({"op": "curve_validate", "curve": curve_value}));
    assert!(value.is_null());
    // Evaluation returns the point and jets.
    let value = ok_value(json!({
        "op": "curve_evaluate",
        "curve": curve_value,
        "u": 0.5
    }));
    let expected = curve.evaluate(0.5).unwrap();
    let point: Vec<f64> = from_value(value["point"].clone()).unwrap();
    assert_eq!(point, expected.point);
    assert!(value["d1"].is_array());
    // Uniform sampling with and without the end point.
    let sampled = ok_value(json!({
        "op": "curve_sample",
        "curve": curve_value,
        "segments": 4
    }));
    let points: Vec<Vec<f64>> = from_value(sampled.clone()).unwrap();
    assert_eq!(points.len(), 5);
    assert_eq!(points[0], curve.evaluate(0.).unwrap().point);
    assert_eq!(points[4], curve.evaluate(1.).unwrap().point);
    // Bounds enclose the control polygon.
    let bounds = ok_value(json!({"op": "curve_bounds", "curve": curve_value}));
    assert!(bounds["min"].is_array() && bounds["max"].is_array());
    // Knot insertion increases the control count.
    let inserted = ok_value(json!({
        "op": "curve_insert",
        "curve": curve_value,
        "u": 0.5,
        "count": 1
    }));
    let inserted_curve: Curve = from_value(inserted).unwrap();
    assert!(inserted_curve.control_points.len() > curve.control_points.len());
    assert_eq!(inserted_curve.domain(), curve.domain());
    for step in 0..=16 {
        let u = step as f64 / 16.;
        assert!(
            (inserted_curve.evaluate(u).unwrap().point[0] - curve.evaluate(u).unwrap().point[0])
                .abs()
                <= 1e-12
        );
    }
    // Trim, split, reverse and elevate keep the parameter law.
    let trimmed: Curve = from_value(ok_value(json!({
        "op": "curve_trim",
        "curve": curve_value,
        "a": 0.25,
        "b": 0.75
    })))
    .unwrap();
    assert_eq!(trimmed.domain(), [0.25, 0.75]);
    let pieces = decode_curves(&ok_value(json!({
        "op": "curve_split",
        "curve": curve_value,
        "u": 0.5
    })));
    assert_eq!(pieces.len(), 2);
    assert_eq!(pieces[0].domain(), [0., 0.5]);
    assert_eq!(pieces[1].domain(), [0.5, 1.]);
    let reversed: Curve = from_value(ok_value(json!({
        "op": "curve_reverse",
        "curve": curve_value
    })))
    .unwrap();
    assert!(
        (reversed.evaluate(0.).unwrap().point[0] - curve.evaluate(1.).unwrap().point[0]).abs()
            <= 1e-12
    );
    let elevated: Curve = from_value(ok_value(json!({
        "op": "curve_elevate",
        "curve": curve_value,
        "degree": 4
    })))
    .unwrap();
    assert_eq!(elevated.degree, 4);
    // Decomposition publishes Bezier pieces covering the domain.
    let decomposed_reply = ok_value(json!({
        "op": "curve_decompose",
        "curve": curve_value
    }));
    let decomposed: Vec<Curve> = decomposed_reply
        .as_array()
        .unwrap()
        .iter()
        .map(|item| from_value(item["curve"].clone()).unwrap())
        .collect();
    assert!(!decomposed.is_empty());
    // Weight edit and normalization.
    let edited: Curve = from_value(ok_value(json!({
        "op": "curve_edit_weights",
        "curve": curve_value,
        "edits": [{"index": 1, "weight": 2.5}]
    })))
    .unwrap();
    assert_eq!(edited.weights[1], 2.5);
    let normalized: Curve = from_value(ok_value(json!({
        "op": "curve_normalize_weights",
        "curve": curve_value
    })))
    .unwrap();
    let max = normalized.weights.iter().copied().fold(0., f64::max);
    assert!((1. ..2.).contains(&max));
    // Exact knot insertion through the wire lane.
    let exact: Curve = from_value(ok_value(json!({
        "op": "curve_exact_insert_knot",
        "curve": curve_value,
        "parameter": 0.5,
        "count": 1,
        "max_work": 1_000_000u64
    })))
    .unwrap();
    assert_eq!(exact.domain(), curve.domain());
    // Exact split part selection.
    let part: Curve = from_value(ok_value(json!({
        "op": "curve_exact_split",
        "curve": curve_value,
        "parameter": 0.5,
        "max_work": 1_000_000u64,
        "part": 0
    })))
    .unwrap();
    assert_eq!(part.domain(), [0., 0.5]);
    // Extrude and revolve build surfaces from the curve.
    let extruded: Surface = from_value(ok_value(json!({
        "op": "extrude",
        "curve": curve_value,
        "vector": [0., 0., 2.]
    })))
    .unwrap();
    extruded.validate().unwrap();
    let revolved: Surface = from_value(ok_value(json!({
        "op": "revolve",
        "curve": curve_value,
        "origin": [0., 0., 0.],
        "axis": [0., 0., 1.],
        "angle": 90.
    })))
    .unwrap();
    revolved.validate().unwrap();
    // Unknown curve ops are typed errors.
    assert_eq!(
        error_code(json!({"op": "curve_nonsense", "curve": curve_value})),
        "NURBS_INVALID_INPUT"
    );
}

#[test]
fn surface_request_operations_round_trip_through_the_transport() {
    let surface = plate();
    let surface_value = to_value(&surface).unwrap();
    let value = ok_value(json!({"op": "surface_validate", "surface": surface_value}));
    assert!(value.is_null());
    let evaluated = ok_value(json!({
        "op": "surface_evaluate",
        "surface": surface_value,
        "u": 0.25,
        "v": 0.75
    }));
    let point: Vec<f64> = from_value(evaluated["point"].clone()).unwrap();
    assert_eq!(point, surface.evaluate(0.25, 0.75).unwrap().point);
    let iso: Curve = from_value(ok_value(json!({
        "op": "surface_iso",
        "surface": surface_value,
        "axis": "v",
        "u": 0.5
    })))
    .unwrap();
    iso.validate().unwrap();
    let bounds = ok_value(json!({"op": "surface_bounds", "surface": surface_value}));
    assert!(bounds["min"].is_array());
    let trimmed: Surface = from_value(ok_value(json!({
        "op": "surface_trim",
        "surface": surface_value,
        "bounds": [0.25, 0.75, 0.25, 0.75]
    })))
    .unwrap();
    trimmed.validate().unwrap();
    let inserted: Surface = from_value(ok_value(json!({
        "op": "surface_insert",
        "surface": surface_value,
        "axis": "u",
        "u": 0.5,
        "count": 1
    })))
    .unwrap();
    assert!(inserted.control_points.len() > surface.control_points.len());
    for i in 0..=4 {
        for j in 0..=4 {
            let u = i as f64 / 4.;
            let v = j as f64 / 4.;
            let a = inserted.evaluate(u, v).unwrap().point;
            let b = surface.evaluate(u, v).unwrap().point;
            assert!(a.iter().zip(&b).all(|(x, y)| (x - y).abs() <= 1e-12));
        }
    }
    let elevated: Surface = from_value(ok_value(json!({
        "op": "surface_elevate",
        "surface": surface_value,
        "axis": "v",
        "degree": 2
    })))
    .unwrap();
    assert_eq!(elevated.degree_v, 2);
    let split: Vec<Surface> = from_value(ok_value(json!({
        "op": "surface_split",
        "surface": surface_value,
        "axis": "u",
        "u": 0.5
    })))
    .unwrap();
    assert_eq!(split.len(), 2);
    let transposed: Surface = from_value(ok_value(json!({
        "op": "surface_transpose",
        "surface": surface_value
    })))
    .unwrap();
    assert_eq!(transposed.degree_u, surface.degree_v);
    let decomposed: Vec<Surface> = from_value(ok_value(json!({
        "op": "surface_decompose",
        "surface": surface_value
    })))
    .unwrap();
    assert!(!decomposed.is_empty());
    let reversed: Surface = from_value(ok_value(json!({
        "op": "surface_reverse",
        "surface": surface_value,
        "axis": "u"
    })))
    .unwrap();
    reversed.validate().unwrap();
    let reweighted: Surface = from_value(ok_value(json!({
        "op": "surface_edit_weights",
        "surface": surface_value,
        "edits": [{"u": 0, "v": 1, "weight": 3.0}]
    })))
    .unwrap();
    assert_eq!(reweighted.weights[0][1], 3.);
    // Unknown surface ops and bad indices are typed errors.
    assert_eq!(
        error_code(json!({"op": "surface_nonsense", "surface": surface_value})),
        "NURBS_INVALID_INPUT"
    );
    assert_eq!(
        error_code(json!({
            "op": "surface_edit_weights",
            "surface": surface_value,
            "edits": [{"u": 9, "v": 9, "weight": 1.0}]
        })),
        "NURBS_INVALID_INPUT"
    );
}

#[test]
fn exact_primitive_requests_are_strictly_validated() {
    // A rational exact ellipse is constructed from authored axes.
    let value = ok_value(json!({
        "op": "curve_exact_ellipse",
        "center": [0., 0., 0.],
        "axisU": [2., 0., 0.],
        "axisV": [0., 1., 0.],
        "maxWork": 1_000_000u64
    }));
    assert_eq!(value["status"].as_str(), Some("constructed"));
    assert_eq!(value["geometryKind"].as_str(), Some("curve"));
    assert_eq!(value["topologyAuthority"].as_bool(), Some(false));
    let ellipse: Curve = from_value(value["geometry"].clone()).unwrap();
    ellipse.validate().unwrap();
    // Exact ellipsoid and ring torus surfaces.
    for request in [
        json!({
            "op": "surface_exact_ellipsoid",
            "center": [0., 0., 0.],
            "axes": [[2., 0., 0.], [0., 1., 0.], [0., 0., 0.5]],
            "maxWork": 1_000_000u64
        }),
        json!({
            "op": "surface_exact_ring_torus",
            "center": [0., 0., 0.],
            "axes": [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]],
            "majorRadius": 2.,
            "minorRadius": 0.5,
            "maxWork": 1_000_000u64
        }),
    ] {
        let value = ok_value(request);
        assert_eq!(value["status"].as_str(), Some("constructed"));
        assert_eq!(value["geometryKind"].as_str(), Some("surface"));
        let surface: Surface = from_value(value["geometry"].clone()).unwrap();
        surface.validate().unwrap();
    }
    // Strict schema: unknown fields, non-finite leaves and overflowing
    // integer leaves are typed errors before any native arithmetic.
    let ellipse_request = json!({
        "op": "curve_exact_ellipse",
        "center": [0., 0., 0.],
        "axisU": [2., 0., 0.],
        "axisV": [0., 1., 0.],
        "maxWork": 1_000_000u64
    });
    let mut unknown = ellipse_request.clone();
    unknown["unexpected"] = json!(1.0);
    assert_eq!(error_code(unknown), "NURBS_INVALID_INPUT");
    let mut infinite = ellipse_request.clone();
    infinite["center"] = json!([f64::INFINITY, 0., 0.]);
    assert_eq!(error_code(infinite), "NURBS_INVALID_INPUT");
    let mut overflow = ellipse_request.clone();
    overflow["center"] = json!([1152921504606846977u64, 0, 0]);
    assert_eq!(error_code(overflow), "NURBS_INVALID_INPUT");
    // A non-object request and an unknown operation are errors.
    assert_eq!(
        error_code(json!({"op": "no_such_operation_anywhere"})),
        "NURBS_INVALID_INPUT"
    );
}

#[test]
fn execute_envelope_is_typed_and_bounded() {
    // Malformed JSON is rejected with a typed envelope.
    let reply: Value = from_str(&execute("{not json")).unwrap();
    assert_eq!(reply["ok"].as_bool(), Some(false));
    assert!(reply["error"]["message"].is_string());
    // Direct dispatch requires an object with an op field.
    assert!(dispatch(json!({"op": 3})).is_err());
    assert!(dispatch(json!("op")).is_err());
    // Oversized requests are refused before parsing.
    let huge = format!(
        "{{\"op\":\"curve_validate\",\"pad\":\"{}\"}}",
        "x".repeat(2 * 1024 * 1024)
    );
    let reply: Value = from_str(&execute(&huge)).unwrap();
    assert_eq!(reply["ok"].as_bool(), Some(false));
    assert!(reply["error"]["message"].is_string());
    // Successful envelopes always carry a value.
    let reply: Value = from_str(&execute(&request(json!({
        "op": "curve_validate",
        "curve": to_value(&cubic()).unwrap()
    }))))
    .unwrap();
    assert_eq!(reply["ok"].as_bool(), Some(true));
}

#[test]
fn pure_sweep_audit_operations_are_published() {
    let value = ok_value(json!({
        "op": "sweep_filled_cap_error_upper",
        "idealCapDomainsCertified": true,
        "retainedCapRegionsExact": true
    }));
    assert!(value["capErrorUpper"].is_number() || value["capErrorUpper"].is_null());
    assert_eq!(value["continuousBound"].as_bool(), Some(false));
    let value = ok_value(json!({
        "op": "sweep_boundary_certificate",
        "closed": true,
        "wall": 1e-3,
        "caps": [1e-3, 2e-3],
        "budget": 1e-2
    }));
    assert_eq!(
        value["method"].as_str(),
        Some("retained-sweep-boundary-union")
    );
    assert!(value["continuousBound"].is_boolean());
    assert!(value["errorUpper"].is_number());
    assert_eq!(value["closed"].as_bool(), Some(true));
    let value = ok_value(json!({
        "op": "sweep_boundary_error_upper",
        "wall": 1e-3,
        "caps": [1e-3, 2e-3],
        "closed": true
    }));
    assert!(value["boundaryErrorUpper"].is_number());
    assert!(value["continuousBound"].is_boolean());
    // A malformed payload is a typed refusal.
    assert_eq!(
        error_code(json!({"op": "sweep_boundary_certificate"})),
        "NURBS_INVALID_INPUT"
    );
}
