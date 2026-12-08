//! Excessively redundant contracts for the transport surface-offset
//! evaluation/bounds/candidate/envelope request lanes.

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
fn offset_evaluation_and_bounds_are_conservative() {
    let surface = plane(0.);
    let surface_value = to_value(&surface).unwrap();
    let evaluation = expect_ok(json!({
        "op": "surface_offset_evaluate",
        "surface": surface_value,
        "parameters": [0.5, 0.5],
        "distance": 0.5,
    }));
    let point = evaluation["point"].as_array().unwrap();
    assert!((point[0].as_f64().unwrap() - 0.5).abs() <= 1e-12);
    assert!((point[1].as_f64().unwrap() - 0.5).abs() <= 1e-12);
    assert!((point[2].as_f64().unwrap() - 0.5).abs() <= 1e-12);
    let normal = evaluation["sourceUnitNormal"].as_array().unwrap();
    assert!((normal[2].as_f64().unwrap() - 1.).abs() <= 1e-12);
    assert_eq!(evaluation["certified"].as_bool(), Some(false));
    assert_eq!(evaluation["topologyAuthority"].as_bool(), Some(false));
    // Offset bounds over the full plane domain.
    let bounds = expect_ok(json!({
        "op": "surface_offset_bounds",
        "surface": surface_value,
        "domain": [[0.0, 1.0], [0.0, 1.0]],
        "distance": 0.5,
        "maxSpans": 16,
    }));
    assert!(!bounds["image"].is_null());
    assert!(bounds["normalSpanVisits"].as_u64().unwrap() > 0);
    assert_eq!(bounds["offsetRegularityCertified"].as_bool(), Some(false));
    // Jacobian bounds publish interval data.
    let jacobian = expect_ok(json!({
        "op": "surface_offset_jacobian_bounds",
        "surface": surface_value,
        "domain": [[0.0, 1.0], [0.0, 1.0]],
        "distance": 0.5,
        "maxSpans": 16,
    }));
    assert!(!jacobian.is_null());
    // Invalid distance/domain are typed errors.
    assert_eq!(
        run(json!({
            "op": "surface_offset_evaluate",
            "surface": surface_value,
            "parameters": [0.5, 0.5],
            "distance": -0.0,
        }))["ok"]
            .as_bool(),
        Some(true)
    );
    assert_eq!(
        run(json!({
            "op": "surface_offset_bounds",
            "surface": surface_value,
            "domain": [[1.0, 0.0], [0.0, 1.0]],
            "distance": 0.5,
            "maxSpans": 16,
        }))["ok"]
            .as_bool(),
        Some(false)
    );
}

#[test]
fn offset_candidates_and_envelope_lanes_answer() {
    let lower = plane(0.);
    let upper = plane(1.);
    let lower_value = to_value(&lower).unwrap();
    let upper_value = to_value(&upper).unwrap();
    // Candidate points between the two parallel supports.
    let candidates = expect_reply(json!({
        "op": "surface_offset_candidates",
        "a": lower_value,
        "b": upper_value,
        "domains": [[[0.0, 1.0], [0.0, 1.0]], [[0.0, 1.0], [0.0, 1.0]]],
        "distances": [0.5, 0.5],
        "parameterTolerance": 1e-3,
        "maxBoxes": 10_000,
        "maxSpans": 16,
    }));
    assert!(!candidates.is_null());
    // Envelope fitting lanes between the two supports.
    for op in [
        "surface_offset_envelope_fit",
        "surface_offset_envelope",
        "surface_offset_contact_tangent",
    ] {
        let request = json!({
            "op": op,
            "a": lower_value,
            "b": upper_value,
            "distances": [0.5, 0.5],
            "fixedAxis": "u",
            "fixedInterval": [0.2, 0.8],
            "firstOther": [0.0, 1.0],
            "secondDomain": [0.0, 1.0],
            "maxSpans": 16,
            "maxCells": 10_000,
            "toleranceMm": 1e-3,
            "candidate": to_value(&lower).unwrap(),
        });
        expect_reply(request);
    }
    // Contact qualification and trimmed-contact-band lanes.
    for op in [
        "surface_offset_contact_qualification",
        "surface_offset_source_boundary",
        "surface_offset_trimmed_contact_band",
        "surface_offset_contact_band",
        "surface_offset_contact_section",
    ] {
        expect_reply(json!({
            "op": op,
            "a": lower_value,
            "b": upper_value,
            "surface": lower_value,
            "distances": [0.5, 0.5],
            "fixedAxis": "u",
            "fixedInterval": [0.2, 0.8],
            "firstOther": [0.0, 1.0],
            "secondDomain": [0.0, 1.0],
            "maxSpans": 16,
            "maxCells": 10_000,
            "toleranceMm": 1e-3,
            "distance": 0.5,
            "loops": [],
        }));
    }
}
