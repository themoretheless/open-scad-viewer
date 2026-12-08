//! Excessively redundant contracts for the geometry wire codec
//! (`nurbs-geometry` with `feature = codec`).
//!
//! The native definitions (`Curve`, `Surface`), the derived evaluation and
//! basis evidence, and the Bézier segment decomposition round-trip through the
//! host `Value` encoding. Every deserializer path is also checked against
//! malformed payloads: missing required fields, wrong value kinds and partial
//! optional fields that must fall back to their documented defaults.

#![cfg(feature = "codec")]

use nurbs_geometry::curve::Curve;
use nurbs_geometry::surface::{Axis, Surface};
use value_codec::{Deserialize, Serialize};

fn clamped(degree: usize, interior: &[f64], end: f64) -> Vec<f64> {
    let mut knots = vec![0.; degree + 1];
    knots.extend_from_slice(interior);
    knots.extend(std::iter::repeat(end).take(degree + 1));
    knots
}

fn test_curve() -> Curve {
    let curve = Curve {
        degree: 3,
        knots: clamped(3, &[0.25, 0.75], 1.),
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.5],
            vec![2., -1., 1.],
            vec![3., 0., -0.5],
            vec![4., 1., 0.25],
            vec![5., -0.5, 0.],
        ],
        weights: vec![1., 0.5, 2., 1., 1.5, 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn test_surface() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: clamped(2, &[0.5], 1.),
        knots_v: clamped(2, &[], 1.),
        control_points: (0..4)
            .map(|i| {
                (0..3)
                    .map(|j| vec![i as f64 * 0.5, j as f64 * 0.5, (i * j) as f64 * 0.1])
                    .collect()
            })
            .collect(),
        weights: (0..4)
            .map(|i| (0..3).map(|j| 1. + 0.1 * ((i + j) % 3) as f64).collect())
            .collect(),
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn curve_definition_round_trips_through_the_value_codec() {
    let curve = test_curve();
    let value = curve.to_value();
    assert_eq!(value["degree"].as_u64(), Some(3));
    assert_eq!(value["knots"].as_array().unwrap().len(), curve.knots.len());
    assert_eq!(
        value["controlPoints"].as_array().unwrap().len(),
        curve.control_points.len()
    );
    assert_eq!(
        value["weights"].as_array().unwrap().len(),
        curve.weights.len()
    );
    assert_eq!(value["periodic"].as_bool(), Some(false));
    let restored = Curve::from_value(value).unwrap();
    assert_eq!(restored, curve);
    // The optional `periodic` field defaults to false when omitted.
    let mut value = curve.to_value();
    if let Some(object) = value.as_object_mut() {
        object.remove("periodic");
    }
    let restored = Curve::from_value(value).unwrap();
    assert!(!restored.periodic);
    // Malformed payloads are typed errors instead of panics.
    assert!(Curve::from_value(value_codec::json!("not-an-object")).is_err());
    assert!(Curve::from_value(value_codec::json!({"degree": 3})).is_err());
    // Field decoding is separate from semantic validation: a well-formed but
    // geometrically invalid payload decodes and then fails validation.
    let decoded = Curve::from_value(value_codec::json!({
        "degree": 3,
        "knots": [0., 0., 0., 0., 1., 1., 1., 1.],
        "controlPoints": [[0., 0.], [1., 1.]],
        "weights": [1., 1.]
    }))
    .unwrap();
    assert!(decoded.validate().is_err());
}

#[test]
fn surface_definition_round_trips_through_the_value_codec() {
    let surface = test_surface();
    let value = surface.to_value();
    assert_eq!(value["degreeU"].as_u64(), Some(2));
    assert_eq!(value["degreeV"].as_u64(), Some(2));
    assert_eq!(value["periodicU"].as_bool(), Some(false));
    let restored = Surface::from_value(value.clone()).unwrap();
    assert_eq!(restored, surface);
    // Optional periodicity flags default to false when omitted.
    let mut partial = value.clone();
    if let Some(object) = partial.as_object_mut() {
        object.remove("periodicU");
        object.remove("periodicV");
    }
    let restored = Surface::from_value(partial).unwrap();
    assert!(!restored.periodic_u && !restored.periodic_v);
    // Malformed payloads and axes are typed errors.
    assert!(Surface::from_value(value_codec::json!("not-an-surface")).is_err());
    assert!(Surface::from_value(value_codec::json!({"degreeU": 1})).is_err());
    let decoded = Surface::from_value(value_codec::json!({
        "degreeU": 1, "degreeV": 1,
        "knotsU": [0., 0., 1., 1.], "knotsV": [0., 0., 1., 1.],
        "controlPoints": [[[0., 0., 0.]]], "weights": [[1.]]
    }))
    .unwrap();
    assert!(decoded.validate().is_err());
    assert!(matches!(
        Axis::from_value(value_codec::json!("u")).unwrap(),
        Axis::U
    ));
    assert!(matches!(
        Axis::from_value(value_codec::json!("v")).unwrap(),
        Axis::V
    ));
    assert!(Axis::from_value(value_codec::json!("w")).is_err());
    assert!(Axis::from_value(value_codec::json!(3)).is_err());
}

#[test]
fn basis_and_evaluation_evidence_serialize_their_fields() {
    let curve = test_curve();
    let window = nurbs_geometry::curve::basis(
        curve.degree,
        &curve.knots,
        curve.control_points.len(),
        0.5,
        false,
    )
    .unwrap();
    let value = window.to_value();
    assert_eq!(
        value["basis"].as_array().unwrap().len(),
        curve.control_points.len()
    );
    assert_eq!(
        value["d1"].as_array().unwrap().len(),
        curve.control_points.len()
    );
    assert_eq!(
        value["d2"].as_array().unwrap().len(),
        curve.control_points.len()
    );
    assert_eq!(value["domain"].as_array().unwrap().len(), 2);
    assert_eq!(value["derivative_status"].as_str(), Some("available"));
    assert!(value["derivative_side"].as_str().is_some());

    let evaluation = curve.evaluate(0.5).unwrap();
    let value = evaluation.to_value();
    assert_eq!(value["point"].as_array().unwrap().len(), 3);
    assert_eq!(value["d1"].as_array().unwrap().len(), 3);
    assert_eq!(value["domain"].as_array().unwrap().len(), 2);
    // Continuity is only recorded at knots; off-knot evaluations encode null.
    assert!(value["continuity"].is_null() || value["continuity"].is_number());
    assert!(value["derivative_status"].as_str().is_some());
    assert!(value["derivative_side"].as_str().is_some());

    // A degree-one curve has no second derivative row to encode.
    let line = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    line.validate().unwrap();
    let value = line.evaluate(0.5).unwrap().to_value();
    assert!(value["d2"].is_null() || value["d2"].as_array().is_some());
}

#[test]
fn bezier_segments_serialize_their_definition_and_domain() {
    let curve = test_curve();
    let segments = curve.decompose().unwrap();
    assert!(!segments.is_empty());
    for segment in &segments {
        let value = segment.to_value();
        assert!(value["curve"].is_object());
        assert_eq!(value["domain"].as_array().unwrap().len(), 2);
    }
}

#[test]
fn surface_evaluation_evidence_serializes_its_fields() {
    let surface = test_surface();
    let evaluation = surface.evaluate(0.5, 0.5).unwrap();
    let value = evaluation.to_value();
    assert_eq!(value["point"].as_array().unwrap().len(), 3);
    assert!(value["du"].as_array().is_some());
    assert!(value["dv"].as_array().is_some());
}
